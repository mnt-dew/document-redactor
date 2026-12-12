//! Сеанс раскладки для инкрементального пересчёта (ADR-0001, вариант C1; S0-23; RISK-1, ED-1,
//! NFR-2).
//!
//! Сеанс хранит абзацы документа и результат shaping и переноса строк каждого абзаца в кэше
//! по хэшу содержимого абзаца (фрагменты и абзацный отступ — всё, от чего зависят переносы при
//! неизменной геометрии). Изменение ([`LayoutPatch`]) пересчитывает заново только абзацы,
//! которых нет в кэше; разбиение на страницы повторяется целиком по готовым строкам (это
//! дёшево: только сложение высот) и сравнивается с прежним, в ответ уходят только
//! изменившиеся страницы ([`LayoutDelta`]).
//!
//! Результат сеанса после любой последовательности изменений совпадает с полной раскладкой
//! [`crate::layout`] того же документа (проверяется тестами).

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::LayoutError;
use crate::engine::{Pager, Prepared, RawLine, break_lines, micros, prepare};
use crate::fonts::{FontSet, font_set};
use crate::shaping::Shaper;
use crate::types::{
    LayoutCompat, LayoutDelta, LayoutPatch, LayoutRequest, LayoutResult, PageGeometry, PageLayout,
    ParagraphInput, RunInput, Timings, check_paragraph_count, check_request_bytes,
};
use crate::units::Emu;

/// Абзац после shaping и переноса строк. Ключ кэша — фрагменты и абзацный отступ.
struct Shaped {
    runs: Vec<RunInput>,
    indent: Emu,
    prepared: Prepared,
    raw: Vec<RawLine>,
}

/// Абзац сеанса.
struct Entry {
    input: ParagraphInput,
    shaped: Arc<Shaped>,
    /// Объём текста, байты UTF-8 (для лимита [`crate::types::MAX_REQUEST_BYTES`]).
    bytes: usize,
}

/// Хэш абзаца для кэша: фрагменты (текст и оформление) и абзацный отступ.
fn shape_key(runs: &[RunInput], indent: Emu) -> u64 {
    let mut h = DefaultHasher::new();
    runs.hash(&mut h);
    indent.hash(&mut h);
    h.finish()
}

fn invalid(what: &str) -> LayoutError {
    LayoutError::InvalidArgument(what.to_owned())
}

/// Сеанс раскладки одного документа.
pub struct LayoutSession {
    geometry: PageGeometry,
    compat: LayoutCompat,
    fonts: &'static FontSet,
    shaper: Shaper<'static>,
    order: Vec<String>,
    entries: HashMap<String, Entry>,
    cache: HashMap<u64, Vec<Arc<Shaped>>>,
    pages: Vec<PageLayout>,
    text_bytes: usize,
}

/// Счётчики одного пересчёта.
#[derive(Default)]
struct Stats {
    shaping: Duration,
    shaped: u32,
}

impl LayoutSession {
    /// Полная раскладка документа и открытие сеанса. Идентификаторы абзацев должны быть
    /// уникальны.
    pub fn open(req: LayoutRequest) -> Result<(Self, LayoutResult), LayoutError> {
        let t0 = Instant::now();
        req.validate()?;
        let fonts = font_set()?;
        let mut session = Self {
            geometry: req.geometry,
            compat: req.compat,
            fonts,
            shaper: Shaper::new(fonts),
            order: Vec::with_capacity(req.paragraphs.len()),
            entries: HashMap::with_capacity(req.paragraphs.len()),
            cache: HashMap::new(),
            pages: Vec::new(),
            text_bytes: 0,
        };
        let mut stats = Stats::default();
        for (i, p) in req.paragraphs.into_iter().enumerate() {
            let bytes = p.validate(&session.geometry, i + 1)?;
            if session.entries.contains_key(&p.id) {
                return Err(invalid("идентификаторы абзацев повторяются"));
            }
            let shaped = session.shaped(&p, &mut stats)?;
            session.order.push(p.id.clone());
            session.text_bytes = session.text_bytes.saturating_add(bytes);
            session.entries.insert(
                p.id.clone(),
                Entry {
                    input: p,
                    shaped,
                    bytes,
                },
            );
        }
        session.pages = session.paginate()?;
        let total = t0.elapsed();
        let result = LayoutResult {
            engine_version: format!("rdk-layout {}", crate::VERSION),
            font_set_hash: fonts.hash().to_owned(),
            pages: session.pages.clone(),
            timings: Timings {
                shaping_us: micros(stats.shaping),
                breaking_us: micros(total.saturating_sub(stats.shaping)),
                total_us: micros(total),
            },
        };
        Ok((session, result))
    }

    /// Текущие страницы сеанса.
    pub fn pages(&self) -> &[PageLayout] {
        &self.pages
    }

    /// Геометрия страницы документа.
    pub fn geometry(&self) -> PageGeometry {
        self.geometry
    }

    /// Абзацы документа в текущем порядке (для вывода раскладки в PDF, S0-24).
    pub fn paragraphs(&self) -> impl Iterator<Item = &ParagraphInput> {
        self.order
            .iter()
            .filter_map(|id| self.entries.get(id).map(|e| &e.input))
    }

    /// Число абзацев.
    pub fn paragraph_count(&self) -> usize {
        self.order.len()
    }

    /// Объём текста документа, байты UTF-8.
    pub fn text_bytes(&self) -> usize {
        self.text_bytes
    }

    /// Число абзацев в кэше shaping (для тестов: кэш не растёт без ограничения).
    pub fn cached_paragraphs(&self) -> usize {
        self.cache.values().map(Vec::len).sum()
    }

    /// Применяет изменение и возвращает изменившиеся страницы. Изменение проверяется целиком
    /// до применения: при ошибке сеанс остаётся прежним (ТЗ 4.3). `patch.session_id` здесь не
    /// проверяется — по нему сеанс выбирает оболочка.
    pub fn update(&mut self, patch: &LayoutPatch) -> Result<LayoutDelta, LayoutError> {
        let t0 = Instant::now();
        check_paragraph_count(patch.upsert.len())?;
        check_paragraph_count(patch.remove.len())?;

        // Изменённые и новые абзацы: проверка, уникальность id, объём текста.
        let mut upsert_ids: HashSet<&str> = HashSet::with_capacity(patch.upsert.len());
        let mut upsert_bytes = Vec::with_capacity(patch.upsert.len());
        let mut added = 0usize;
        for (i, p) in patch.upsert.iter().enumerate() {
            upsert_bytes.push(p.validate(&self.geometry, i + 1)?);
            if !upsert_ids.insert(p.id.as_str()) {
                return Err(invalid("абзац передан в изменениях дважды"));
            }
            if !self.entries.contains_key(&p.id) {
                added += 1;
            }
        }
        let mut removed: HashSet<&str> = HashSet::with_capacity(patch.remove.len());
        for id in &patch.remove {
            if !self.entries.contains_key(id) {
                return Err(invalid("удаляемый абзац не найден"));
            }
            if upsert_ids.contains(id.as_str()) {
                return Err(invalid("абзац одновременно изменён и удалён"));
            }
            if !removed.insert(id.as_str()) {
                return Err(invalid("абзац удалён дважды"));
            }
        }
        let count = self.entries.len() - removed.len() + added;
        check_paragraph_count(count)?;
        match &patch.order {
            Some(order) => {
                if order.len() != count {
                    return Err(invalid("порядок абзацев не совпадает с их составом"));
                }
                let mut seen: HashSet<&str> = HashSet::with_capacity(order.len());
                for id in order {
                    let known = upsert_ids.contains(id.as_str())
                        || (self.entries.contains_key(id) && !removed.contains(id.as_str()));
                    if !known || !seen.insert(id.as_str()) {
                        return Err(invalid("порядок абзацев не совпадает с их составом"));
                    }
                }
            }
            None => {
                if added > 0 || !removed.is_empty() {
                    return Err(invalid(
                        "при добавлении или удалении абзацев нужен порядок абзацев",
                    ));
                }
            }
        }
        let mut bytes = self.text_bytes;
        let underflow = || LayoutError::Internal("неверный учёт объёма текста".to_owned());
        for id in &removed {
            let old = self.entries.get(*id).map_or(0, |e| e.bytes);
            bytes = bytes.checked_sub(old).ok_or_else(underflow)?;
        }
        for (p, b) in patch.upsert.iter().zip(&upsert_bytes) {
            let old = self.entries.get(&p.id).map_or(0, |e| e.bytes);
            bytes = bytes.checked_sub(old).ok_or_else(underflow)?;
            bytes = bytes.saturating_add(*b);
        }
        check_request_bytes(bytes)?;

        // Shaping до изменения состояния: ошибка шрифта не оставит сеанс наполовину изменённым
        // (лишние записи кэша уберёт следующая уборка).
        let mut stats = Stats::default();
        let mut fresh = Vec::with_capacity(patch.upsert.len());
        for (p, b) in patch.upsert.iter().zip(upsert_bytes) {
            let shaped = self.shaped(p, &mut stats)?;
            fresh.push(Entry {
                input: p.clone(),
                shaped,
                bytes: b,
            });
        }

        for id in &patch.remove {
            self.entries.remove(id);
        }
        for e in fresh {
            self.entries.insert(e.input.id.clone(), e);
        }
        if let Some(order) = &patch.order {
            self.order.clone_from(order);
        }
        self.text_bytes = bytes;
        self.collect_cache();

        let pages = self.paginate()?;
        let changed_pages: Vec<PageLayout> = pages
            .iter()
            .enumerate()
            .filter(|(i, page)| self.pages.get(*i) != Some(*page))
            .map(|(_, page)| page.clone())
            .collect();
        let page_count = u32::try_from(pages.len())
            .map_err(|_| LayoutError::Internal("слишком много страниц".to_owned()))?;
        self.pages = pages;
        let total = t0.elapsed();
        Ok(LayoutDelta {
            changed_pages,
            page_count,
            shaped_paragraphs: stats.shaped,
            timings: Timings {
                shaping_us: micros(stats.shaping),
                breaking_us: micros(total.saturating_sub(stats.shaping)),
                total_us: micros(total),
            },
        })
    }

    /// Абзац из кэша по хэшу или заново (shaping и перенос строк).
    fn shaped(
        &mut self,
        p: &ParagraphInput,
        stats: &mut Stats,
    ) -> Result<Arc<Shaped>, LayoutError> {
        let indent = p.first_line_indent_emu;
        let key = shape_key(&p.runs, indent);
        if let Some(hit) = self
            .cache
            .get(&key)
            .and_then(|v| v.iter().find(|s| s.indent == indent && s.runs == p.runs))
        {
            return Ok(Arc::clone(hit));
        }
        let ts = Instant::now();
        let prepared = prepare(self.fonts, &mut self.shaper, p)?;
        stats.shaping += ts.elapsed();
        stats.shaped = stats.shaped.saturating_add(1);
        let content_w = i64::from(self.geometry.content_width());
        let raw = break_lines(&prepared, content_w - i64::from(indent), content_w);
        let shaped = Arc::new(Shaped {
            runs: p.runs.clone(),
            indent,
            prepared,
            raw,
        });
        self.cache.entry(key).or_default().push(Arc::clone(&shaped));
        Ok(shaped)
    }

    /// Убирает из кэша абзацы, которых нет в документе: кэш не больше документа.
    fn collect_cache(&mut self) {
        self.cache.retain(|_, list| {
            list.retain(|s| Arc::strong_count(s) > 1);
            !list.is_empty()
        });
    }

    /// Разбиение на страницы по готовым строкам абзацев.
    fn paginate(&self) -> Result<Vec<PageLayout>, LayoutError> {
        let mut pager = Pager::new(&self.geometry, self.compat, self.fonts);
        for id in &self.order {
            let e = self
                .entries
                .get(id)
                .ok_or_else(|| LayoutError::Internal("нет абзаца из порядка".to_owned()))?;
            pager.place(&e.input, &e.shaped.prepared, &e.shaped.raw)?;
        }
        pager.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corpus::synthetic_contract;
    use crate::layout;
    use crate::types::Align;

    fn run(text: &str) -> RunInput {
        RunInput {
            text: text.to_owned(),
            font_family: "Times New Roman".to_owned(),
            size_half_pt: 28,
            bold: false,
            italic: false,
        }
    }

    fn para(id: &str, text: &str) -> ParagraphInput {
        ParagraphInput {
            id: id.to_owned(),
            runs: vec![run(text)],
            align: Align::Justify,
            first_line_indent_emu: 450_000,
            line_spacing240: 360,
            space_before_emu: 0,
            space_after_emu: 0,
        }
    }

    fn patch(
        upsert: Vec<ParagraphInput>,
        remove: &[&str],
        order: Option<&[String]>,
    ) -> LayoutPatch {
        LayoutPatch {
            session_id: "s".to_owned(),
            upsert,
            remove: remove.iter().map(|s| (*s).to_owned()).collect(),
            order: order.map(<[String]>::to_vec),
        }
    }

    /// Применяет дельту к страницам, как интерфейс.
    fn apply(pages: &mut Vec<PageLayout>, delta: &LayoutDelta) {
        for page in &delta.changed_pages {
            let i = page.index as usize;
            if i < pages.len() {
                pages[i] = page.clone();
            } else {
                assert_eq!(i, pages.len(), "страницы дельты идут подряд в конце");
                pages.push(page.clone());
            }
        }
        pages.truncate(delta.page_count as usize);
    }

    fn full(req: &LayoutRequest) -> Vec<PageLayout> {
        layout(req).unwrap().pages
    }

    fn small() -> LayoutRequest {
        synthetic_contract(3, 11)
    }

    #[test]
    fn open_equals_full_layout() {
        let req = small();
        let (s, res) = LayoutSession::open(req.clone()).unwrap();
        assert_eq!(res.pages, full(&req));
        assert_eq!(s.pages(), res.pages.as_slice());
        assert_eq!(s.paragraph_count(), req.paragraphs.len());
    }

    #[test]
    fn edit_equals_full_relayout_and_uses_cache() {
        let mut req = small();
        let (mut s, res) = LayoutSession::open(req.clone()).unwrap();
        let mut pages = res.pages;
        // Ввод символа в середину третьего абзаца.
        let mut p = req.paragraphs[2].clone();
        p.runs[0].text.insert_str(0, "Длинное вставленное слово ");
        req.paragraphs[2] = p.clone();
        let delta = s.update(&patch(vec![p], &[], None)).unwrap();
        assert_eq!(delta.shaped_paragraphs, 1);
        apply(&mut pages, &delta);
        assert_eq!(pages, full(&req));
        assert_eq!(s.pages(), pages.as_slice());
        // Повтор того же содержимого — из кэша, страницы не меняются.
        let same = req.paragraphs[2].clone();
        let delta = s.update(&patch(vec![same], &[], None)).unwrap();
        assert_eq!(delta.shaped_paragraphs, 0);
        assert!(delta.changed_pages.is_empty());
    }

    #[test]
    fn only_changed_pages_are_returned() {
        let mut req = synthetic_contract(20, 5);
        let (mut s, res) = LayoutSession::open(req.clone()).unwrap();
        assert!(res.pages.len() > 3);
        // Изменение последнего абзаца не трогает первые страницы.
        let last = req.paragraphs.len() - 1;
        let mut p = req.paragraphs[last].clone();
        p.runs[0].text.push('!');
        req.paragraphs[last] = p.clone();
        let delta = s.update(&patch(vec![p], &[], None)).unwrap();
        assert!(!delta.changed_pages.is_empty());
        let first = delta.changed_pages[0].index as usize;
        assert!(first >= res.pages.len() - 2, "изменена страница {first}");
        let mut pages = res.pages;
        apply(&mut pages, &delta);
        assert_eq!(pages, full(&req));
    }

    #[test]
    fn insert_remove_and_reorder_equal_full_relayout() {
        let mut req = small();
        let (mut s, res) = LayoutSession::open(req.clone()).unwrap();
        let mut pages = res.pages;

        // Enter: абзац делится на два (изменённый + новый после него).
        let mut a = req.paragraphs[3].clone();
        let text = a.runs[0].text.clone();
        let cut = text.char_indices().nth(5).map_or(0, |(b, _)| b);
        a.runs[0].text = text[..cut].to_owned();
        let mut b = a.clone();
        b.id = "00000000-0000-4000-8000-0000000000ff".to_owned();
        b.runs[0].text = text[cut..].to_owned();
        req.paragraphs[3] = a.clone();
        req.paragraphs.insert(4, b.clone());
        let order: Vec<String> = req.paragraphs.iter().map(|p| p.id.clone()).collect();
        let delta = s.update(&patch(vec![a, b], &[], Some(&order))).unwrap();
        apply(&mut pages, &delta);
        assert_eq!(pages, full(&req));

        // Удаление и перестановка.
        let removed = req.paragraphs.remove(1);
        req.paragraphs.swap(2, 5);
        let order: Vec<String> = req.paragraphs.iter().map(|p| p.id.clone()).collect();
        let delta = s
            .update(&patch(Vec::new(), &[removed.id.as_str()], Some(&order)))
            .unwrap();
        assert_eq!(
            delta.shaped_paragraphs, 0,
            "перестановка без пересчёта абзацев"
        );
        apply(&mut pages, &delta);
        assert_eq!(pages, full(&req));

        // Удаление почти всего: страниц становится меньше.
        let keep = req.paragraphs[0].clone();
        let ids: Vec<String> = req.paragraphs[1..].iter().map(|p| p.id.clone()).collect();
        let refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        req.paragraphs.truncate(1);
        let delta = s
            .update(&patch(
                Vec::new(),
                &refs,
                Some(std::slice::from_ref(&keep.id)),
            ))
            .unwrap();
        assert_eq!(delta.page_count, 1);
        apply(&mut pages, &delta);
        assert_eq!(pages, full(&req));
        assert_eq!(s.cached_paragraphs(), 1, "кэш не хранит удалённые абзацы");
    }

    #[test]
    fn many_random_edits_equal_full_relayout() {
        let mut req = small();
        let (mut s, res) = LayoutSession::open(req.clone()).unwrap();
        let mut pages = res.pages;
        let mut seed = 7u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for step in 0..60 {
            let i = next(req.paragraphs.len());
            let mut p = req.paragraphs[i].clone();
            match step % 6 {
                0 => p.runs.push(run(" вставка «текста» – и ещё")),
                1 => {
                    if let Some(r) = p.runs.last_mut() {
                        let keep = r.text.char_indices().nth(3).map_or(0, |(b, _)| b);
                        r.text.truncate(keep);
                    }
                }
                2 => p.runs.insert(0, run("Начало ")),
                // Свойства абзаца без изменения текста: выравнивание, интервалы, отступ
                // (отступ меняет ключ кэша, остальное — только размещение строк).
                3 => {
                    p.align = [Align::Left, Align::Center, Align::Right, Align::Justify][next(4)];
                }
                4 => {
                    p.line_spacing240 = [240, 276, 360][next(3)];
                    p.space_before_emu = [0, 76_200, 152_400][next(3)];
                    p.space_after_emu = [0, 76_200][next(2)];
                }
                _ => p.first_line_indent_emu = [0, 450_000, -360_000][next(3)],
            }
            req.paragraphs[i] = p.clone();
            let delta = s.update(&patch(vec![p], &[], None)).unwrap();
            apply(&mut pages, &delta);
            assert_eq!(pages, full(&req), "шаг {step}");
        }
        assert!(s.cached_paragraphs() <= req.paragraphs.len());
    }

    #[test]
    fn invalid_patches_leave_session_unchanged() {
        let req = LayoutRequest {
            geometry: PageGeometry::gost_a4(),
            paragraphs: vec![para("a", "Первый"), para("b", "Второй")],
            compat: LayoutCompat::default(),
        };
        let (mut s, res) = LayoutSession::open(req).unwrap();
        let ab = ["a".to_owned(), "b".to_owned()];
        let bad = [
            // Новый абзац без порядка.
            patch(vec![para("c", "x")], &[], None),
            // Удаление без порядка.
            patch(Vec::new(), &["b"], None),
            // Неизвестный удаляемый абзац.
            patch(Vec::new(), &["zz"], Some(&ab)),
            // Абзац изменён и удалён.
            patch(vec![para("a", "x")], &["a"], Some(&["b".to_owned()])),
            // Дважды в изменениях.
            patch(vec![para("a", "x"), para("a", "y")], &[], None),
            // Порядок с неизвестным id, с повтором, неполный.
            patch(Vec::new(), &[], Some(&["a".to_owned(), "zz".to_owned()])),
            patch(Vec::new(), &[], Some(&["a".to_owned(), "a".to_owned()])),
            patch(Vec::new(), &[], Some(&["a".to_owned()])),
            // Неверные параметры абзаца.
            patch(vec![para("", "x")], &[], None),
            {
                let mut p = para("a", "x");
                p.line_spacing240 = 0;
                patch(vec![p], &[], None)
            },
        ];
        for (i, p) in bad.iter().enumerate() {
            let e = s.update(p).unwrap_err();
            assert!(
                matches!(e, LayoutError::InvalidArgument(_)),
                "случай {i}: {e:?}"
            );
            assert_eq!(s.pages(), res.pages.as_slice(), "случай {i}");
            assert_eq!(s.paragraph_count(), 2, "случай {i}");
        }
    }

    #[test]
    fn duplicate_ids_rejected_on_open() {
        let req = LayoutRequest {
            geometry: PageGeometry::gost_a4(),
            paragraphs: vec![para("a", "x"), para("a", "y")],
            compat: LayoutCompat::default(),
        };
        assert!(matches!(
            LayoutSession::open(req),
            Err(LayoutError::InvalidArgument(_))
        ));
    }

    #[test]
    fn empty_line_carries_font() {
        let mut p = para("a", "Текст");
        p.runs.push(RunInput {
            text: "\n".to_owned(),
            font_family: "Arial".to_owned(),
            size_half_pt: 20,
            bold: true,
            italic: false,
        });
        let mut empty = para("b", "");
        empty.runs.clear();
        let req = LayoutRequest {
            geometry: PageGeometry::gost_a4(),
            paragraphs: vec![p, empty],
            compat: LayoutCompat::default(),
        };
        let (_, res) = LayoutSession::open(req).unwrap();
        let lines: Vec<_> = res.pages.iter().flat_map(|p| &p.lines).collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].empty_font, None);
        // Пустая строка после Shift+Enter в конце абзаца — шрифт разрыва (Arial → Liberation Sans).
        let f = lines[1].empty_font.as_ref().unwrap();
        assert_eq!(
            (f.layout_family.as_str(), f.size_half_pt, f.bold, f.italic),
            ("Liberation Sans", 20, true, false)
        );
        // Пустой абзац — strut по умолчанию (Times New Roman 14 → PT Astra Serif).
        let f = lines[2].empty_font.as_ref().unwrap();
        assert_eq!(
            (f.layout_family.as_str(), f.size_half_pt),
            ("PT Astra Serif", 28)
        );
    }

    #[test]
    fn update_of_100_pages_is_fast_in_release() {
        if cfg!(debug_assertions) {
            return; // замер имеет смысл только в release
        }
        let mut req = synthetic_contract(crate::corpus::SECTIONS_100_PAGES, 2026);
        let (mut s, _) = LayoutSession::open(req.clone()).unwrap();
        let mut p = req.paragraphs[5].clone();
        p.runs[0].text.push('ж');
        req.paragraphs[5] = p.clone();
        let delta = s.update(&patch(vec![p], &[], None)).unwrap();
        assert!(delta.timings.total_us < 20_000, "{:?}", delta.timings);
    }
}
