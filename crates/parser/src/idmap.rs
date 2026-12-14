//! Карта структуры и восстановление UUID (S1-16; ADR-0008, п. 3).
//!
//! Закладка `_rdk…` — подсказка, а не гарантия: Word удаляет закладку нулевой длины, если
//! текст абзаца заменён целиком (S1-03). Поэтому при импорте своего экспорта UUID
//! восстанавливаются в три ступени:
//! 1. **якоря** — СЕ с закладкой, согласующейся с картой, получает UUID из закладки (делает
//!    построитель дерева);
//! 2. **промежутки между якорями** — СЕ без закладки сопоставляется с записями карты того же
//!    родителя, лежащими между соседними якорями: сначала по виду и номеру, затем по порядку
//!    среди СЕ одного вида, если их число в промежутке и в карте совпало;
//! 3. **остальное** получает новый UUID; если в карте остались неопознанные записи такого же
//!    вида (неоднозначность), ставится находка `idNotRestored`.
//!
//! Карту (`customXml/itemN.xml`, дерево `id → вид, родитель, номер, порядок`, без текста
//! документа) пишет и читает `io_docx`; здесь — только её модель в памяти.

use std::collections::{HashMap, HashSet};

use rdk_model::{Ce, CeId, CeKind, Document};

/// Запись карты: одна СЕ.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapEntry {
    pub id: CeId,
    pub kind: CeKind,
    /// Родитель: `None` — корень документа (и сноски).
    pub parent: Option<CeId>,
    /// `CeNumber.text` (без знака после номера).
    pub number: Option<String>,
}

/// Карта структуры: записи в порядке обхода дерева (порядок — часть карты).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StructureMap {
    pub entries: Vec<MapEntry>,
}

impl StructureMap {
    /// Карта документа: дерево `body` (у строки таблицы — потомки ячеек), затем сноски.
    /// Колонтитулы в карту не входят.
    pub fn from_document(doc: &Document) -> Self {
        fn rec(ce: &Ce, parent: Option<CeId>, out: &mut Vec<MapEntry>) {
            out.push(MapEntry {
                id: ce.id,
                kind: ce.kind,
                parent,
                number: ce.number.as_ref().map(|n| n.text.clone()),
            });
            for c in &ce.children {
                rec(c, Some(ce.id), out);
            }
            for cell in ce.cells.iter().flatten() {
                for c in &cell.content {
                    rec(c, Some(ce.id), out);
                }
            }
        }
        let mut entries = Vec::new();
        for ce in doc.body.iter().chain(&doc.footnotes) {
            rec(ce, None, &mut entries);
        }
        Self { entries }
    }
}

/// Восстановление UUID по карте для СЕ, оставшихся без якоря.
pub(crate) struct Restorer<'a> {
    by_parent: HashMap<Option<CeId>, Vec<&'a MapEntry>>,
    /// UUID, уже закреплённые за СЕ документа (якоря и восстановленные).
    pub used: HashSet<CeId>,
    /// Временные идентификаторы СЕ, чьё восстановление неоднозначно.
    pub ambiguous: Vec<CeId>,
    /// Временный идентификатор → восстановленный.
    pub renames: HashMap<CeId, CeId>,
}

impl<'a> Restorer<'a> {
    pub fn new(map: &'a StructureMap, used: HashSet<CeId>) -> Self {
        let mut by_parent: HashMap<Option<CeId>, Vec<&MapEntry>> = HashMap::new();
        for e in &map.entries {
            by_parent.entry(e.parent).or_default().push(e);
        }
        Self {
            by_parent,
            used,
            ambiguous: Vec::new(),
            renames: HashMap::new(),
        }
    }

    /// Обходит потомков `kids` родителя `parent`: восстанавливает их UUID и спускается ниже.
    /// `pending` — множество временных идентификаторов; восстановленные из него удаляются.
    pub fn restore_tree(
        &mut self,
        kids: &mut [Ce],
        parent: Option<CeId>,
        footnotes: bool,
        pending: &mut HashSet<CeId>,
    ) {
        self.level(kids, parent, footnotes, pending);
        for k in kids.iter_mut() {
            let id = k.id;
            self.restore_tree(&mut k.children, Some(id), false, pending);
            for cell in k.cells.iter_mut().flatten() {
                self.restore_tree(&mut cell.content, Some(id), false, pending);
            }
        }
    }

    fn level(
        &mut self,
        kids: &mut [Ce],
        parent: Option<CeId>,
        footnotes: bool,
        pending: &mut HashSet<CeId>,
    ) {
        let Some(list) = self.by_parent.get(&parent) else {
            return;
        };
        let cands: Vec<&MapEntry> = list
            .iter()
            .copied()
            .filter(|e| (e.kind == CeKind::Footnote) == footnotes)
            .collect();
        if cands.is_empty() {
            return;
        }
        let pos: HashMap<CeId, usize> = cands.iter().enumerate().map(|(i, e)| (e.id, i)).collect();
        // Промежутки: подряд идущие СЕ без якоря и границы по карте.
        let mut gaps: Vec<(Vec<usize>, usize, usize)> = Vec::new();
        let mut gap: Vec<usize> = Vec::new();
        let mut left = 0usize;
        for (i, k) in kids.iter().enumerate() {
            if pending.contains(&k.id) {
                gap.push(i);
            } else if let Some(&p) = pos.get(&k.id) {
                if !gap.is_empty() {
                    gaps.push((std::mem::take(&mut gap), left, p));
                }
                left = left.max(p + 1);
            }
        }
        if !gap.is_empty() {
            gaps.push((gap, left, cands.len()));
        }
        for (gap, l, r) in gaps {
            let slice: Vec<&MapEntry> = cands
                .get(l..r.max(l))
                .unwrap_or(&[])
                .iter()
                .copied()
                .filter(|e| !self.used.contains(&e.id))
                .collect();
            self.match_gap(kids, &gap, &slice, pending);
        }
    }

    fn match_gap(
        &mut self,
        kids: &mut [Ce],
        gap: &[usize],
        cands: &[&MapEntry],
        pending: &mut HashSet<CeId>,
    ) {
        let mut kid_taken: Vec<Option<CeId>> = vec![None; gap.len()];
        let mut cand_taken = vec![false; cands.len()];

        // Ступень 2а: по виду и номеру, только однозначные пары.
        let mut kid_by: HashMap<(CeKind, &str), Vec<usize>> = HashMap::new();
        for (gi, &ki) in gap.iter().enumerate() {
            if let Some(k) = kids.get(ki)
                && let Some(n) = &k.number
            {
                kid_by
                    .entry((k.kind, n.text.as_str()))
                    .or_default()
                    .push(gi);
            }
        }
        let mut cand_by: HashMap<(CeKind, &str), Vec<usize>> = HashMap::new();
        for (ci, e) in cands.iter().enumerate() {
            if let Some(n) = &e.number {
                cand_by.entry((e.kind, n.as_str())).or_default().push(ci);
            }
        }
        for (key, gs) in &kid_by {
            if let (&[gi], Some(&[ci])) = (gs.as_slice(), cand_by.get(key).map(Vec::as_slice)) {
                kid_taken[gi] = cands.get(ci).map(|e| e.id);
                cand_taken[ci] = true;
            }
        }

        // Ступень 2б: по порядку среди СЕ одного вида, если их число совпало.
        let mut kids_left: HashMap<CeKind, Vec<usize>> = HashMap::new();
        for (gi, &ki) in gap.iter().enumerate() {
            if kid_taken[gi].is_none()
                && let Some(k) = kids.get(ki)
            {
                kids_left.entry(k.kind).or_default().push(gi);
            }
        }
        let mut cands_left: HashMap<CeKind, Vec<usize>> = HashMap::new();
        for (ci, e) in cands.iter().enumerate() {
            if !cand_taken[ci] {
                cands_left.entry(e.kind).or_default().push(ci);
            }
        }
        let mut unmatched_kinds: HashSet<CeKind> = HashSet::new();
        for (kind, gs) in &kids_left {
            match cands_left.get(kind) {
                Some(cs) if cs.len() == gs.len() => {
                    for (&gi, &ci) in gs.iter().zip(cs) {
                        kid_taken[gi] = cands.get(ci).map(|e| e.id);
                        cand_taken[ci] = true;
                    }
                }
                // Неоднозначно: в промежутке остались записи карты того же вида.
                Some(cs) if !cs.is_empty() => {
                    unmatched_kinds.insert(*kind);
                }
                _ => {}
            }
        }

        for (gi, &ki) in gap.iter().enumerate() {
            let Some(k) = kids.get_mut(ki) else { continue };
            match kid_taken[gi] {
                Some(new) if !self.used.contains(&new) => {
                    let old = k.id;
                    k.id = new;
                    self.used.insert(new);
                    pending.remove(&old);
                    self.renames.insert(old, new);
                }
                Some(_) => {}
                None if unmatched_kinds.contains(&k.kind) => self.ambiguous.push(k.id),
                None => {}
            }
        }
    }
}
