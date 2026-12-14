//! Структурные правки дерева СЕ (S1-09; IO-5, основа ED-9; ADR-0006 «Уточнения S1-09»).
//!
//! Операции меняют только положение СЕ в дереве; текст, UUID и номера СЕ остаются как есть.
//! После любой правки вызывается [`Document::validate`]: если дерево стало недопустимым,
//! правка откатывается и возвращается [`EditError::Invalid`].
//!
//! Решения:
//! - **Номера не пересчитываются.** `apply` не вызывает `numbering`: канонические записи
//!   (`CeNumber.text`) остаются как были. Перенумерация — отдельный шаг (разбор, ED-3).
//!   Вид СЕ при смене уровня меняется (`point` ⇄ `subpoint`), номер при этом сохраняется.
//! - `outdent` — как в Word: СЕ выходит на уровень родителя, а следующие за ней соседи
//!   становятся её потомками (с приведением вида). Порядок текста не меняется.
//! - Данные для отмены — снимки потомков одного контейнера «до» и «после» правки;
//!   `apply` + `undo` возвращают исходное дерево, включая UUID. Если контейнер с тех пор
//!   изменён другой правкой, отмена отказывает ([`EditError::Stale`]).

use crate::ce::{Ce, CeKind};
use crate::document::{Document, SectionSetup};
use crate::ids::{CeId, IdSource};
use crate::inline::Inline;
use crate::validate::Invariant;

/// Структурная правка (план этапа 1, раздел 3.3). Остальные операции контракта
/// (`setKind`, `setNumber`, `setCard`, `resolveFinding`) относятся к сеансу проверки
/// импорта (S1-22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StructureEdit {
    /// Сделать СЕ последним потомком предыдущей СЕ того же родителя («понизить уровень»).
    Indent { id: CeId },
    /// Вынести СЕ из родителя на его уровень, сразу после родителя; следующие за ней
    /// соседи становятся её потомками.
    Outdent { id: CeId },
    /// Перенести содержимое СЕ в конец предыдущей СЕ; сама СЕ (её UUID, номер) исчезает.
    MergeIntoPrevious { id: CeId },
    /// Сделать из абзаца отдельную СЕ вида «как у соседей» или `other`.
    SplitOut { id: CeId },
}

/// Причина отказа в правке; документ при отказе не меняется.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("СЕ {0} не найдена в основном дереве документа")]
    NotFound(CeId),
    #[error("операция неприменима к СЕ вида {0:?}")]
    Unsupported(CeKind),
    #[error("у СЕ нет предыдущей СЕ того же родителя")]
    NoPreviousSibling,
    #[error("предыдущая СЕ не может принять содержимое")]
    NoContainer,
    #[error("СЕ верхнего уровня: выносить некуда")]
    TopLevel,
    #[error("абзац или таблицу можно вынести, только если за ними нет других СЕ родителя")]
    NotLastChild,
    #[error("первый абзац пункта или подпункта нельзя выделить в отдельную СЕ")]
    FirstParagraph,
    #[error("статусы или ссылки на изменяющий документ у СЕ различаются")]
    StatusMismatch,
    #[error("на СЕ {0} есть ссылки (ceRef): слияние сделало бы их недействительными")]
    HasReferences(CeId),
    #[error("недопустимый путь или индекс в дереве (внутренняя ошибка)")]
    BadPath,
    #[error("дерево изменено после этой правки: отмена отклонена")]
    Stale,
    #[error("после правки дерево недопустимо ({} наруш.)", .0.len())]
    Invalid(Vec<Invariant>),
}

/// Данные для отмены и повтора: снимки потомков контейнера «до» и «после» правки и
/// разделов документа. Стек отмены ограничивает вызывающий (каждая запись хранит
/// копии потомков контейнера). Текстовые правки ED-9 этот механизм не покрывает.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditUndo {
    /// Контейнер (`None` — корень документа).
    scope: Option<CeId>,
    /// Что вернуть при `undo` (для повтора — состояние после правки).
    restore: Vec<Ce>,
    /// Что должно лежать в контейнере сейчас.
    expect: Vec<Ce>,
    sections_restore: Vec<SectionSetup>,
    sections_expect: Vec<SectionSetup>,
    /// Для `splitOut` вида `other`: СЕ, для которой вызывающий создаёт находку PARSE-3.
    pub unrecognized: Option<CeId>,
}

/// Отказ в отмене: причина и нетронутая запись (её можно сохранить в стеке).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoRefused {
    pub error: EditError,
    pub undo: EditUndo,
}

impl EditUndo {
    /// Вернуть дерево к состоянию до правки. Возвращает данные для повтора правки (её
    /// `undo` повторяет правку). Отменять нужно в порядке, обратном применению; если
    /// контейнер или разделы уже изменены, — [`EditError::Stale`]. При отказе документ не
    /// меняется, запись возвращается вместе с ошибкой.
    pub fn undo(self, doc: &mut Document) -> Result<Self, Box<UndoRefused>> {
        let refuse = |error: EditError, undo: Self| Box::new(UndoRefused { error, undo });
        let Some(path) = container_path(&doc.body, self.scope) else {
            return Err(refuse(EditError::Stale, self));
        };
        if doc.sections != self.sections_expect {
            return Err(refuse(EditError::Stale, self));
        }
        let matches = match children_mut(&mut doc.body, &path) {
            Ok(slot) => *slot == self.expect,
            Err(e) => return Err(refuse(e, self)),
        };
        if !matches {
            return Err(refuse(EditError::Stale, self));
        }
        let restored = self.restore.clone();
        let sections_restored = self.sections_restore.clone();
        let Ok(slot) = children_mut(&mut doc.body, &path) else {
            return Err(refuse(EditError::BadPath, self));
        };
        let current = std::mem::replace(slot, restored.clone());
        let sections_current = std::mem::replace(&mut doc.sections, sections_restored.clone());
        if let Err(errs) = doc.validate() {
            // Снимок «до» недопустим сам по себе: вернуть как было.
            if let Ok(slot) = children_mut(&mut doc.body, &path) {
                *slot = current;
            }
            doc.sections = sections_current;
            return Err(refuse(EditError::Invalid(errs), self));
        }
        Ok(Self {
            scope: self.scope,
            restore: current,
            expect: restored,
            sections_restore: sections_current,
            sections_expect: sections_restored,
            unrecognized: self.unrecognized,
        })
    }
}

/// Применить правку. `ids` выдаёт UUID новым СЕ (абзац из наименования при слиянии,
/// обёртка при `splitOut`).
pub fn apply(
    doc: &mut Document,
    op: &StructureEdit,
    ids: &mut dyn IdSource,
) -> Result<EditUndo, EditError> {
    match *op {
        StructureEdit::Indent { id } => {
            let (scope, i) = locate(doc, id, 1)?;
            run(doc, scope, |v, _| indent(v, i).map(|()| None))
        }
        StructureEdit::Outdent { id } => {
            let path = find_path(&doc.body, id).ok_or(EditError::NotFound(id))?;
            if path.len() < 2 {
                return Err(EditError::TopLevel);
            }
            let (scope, tail) = path.split_at(path.len() - 2);
            let (j, k) = match tail {
                [j, k] => (*j, *k),
                _ => return Err(EditError::BadPath),
            };
            run(doc, scope.to_vec(), |v, kind| {
                outdent(v, kind, j, k).map(|()| None)
            })
        }
        StructureEdit::MergeIntoPrevious { id } => {
            if is_referenced(doc, id) {
                return Err(EditError::HasReferences(id));
            }
            let (scope, i) = locate(doc, id, 1)?;
            run(doc, scope, |v, _| merge(v, i, ids).map(|()| None))
        }
        StructureEdit::SplitOut { id } => split_out(doc, id, ids),
    }
}

/// Есть ли в документе ссылки `ceRef` на СЕ.
fn is_referenced(doc: &Document, id: CeId) -> bool {
    fn has(items: &[Inline], id: CeId) -> bool {
        items
            .iter()
            .any(|i| matches!(i, Inline::CeRef { id: r } if *r == id))
    }
    let mut found = false;
    doc.walk(&mut |c, _| {
        found |= c.content.as_deref().is_some_and(|t| has(t, id))
            || c.heading.as_deref().is_some_and(|t| has(t, id));
    });
    found
}

/// Путь к СЕ в основном дереве (по `children`; ячейки, сноски и колонтитулы не затрагиваются).
fn find_path(list: &[Ce], id: CeId) -> Option<Vec<usize>> {
    for (i, c) in list.iter().enumerate() {
        if c.id == id {
            return Some(vec![i]);
        }
        if let Some(mut rest) = find_path(&c.children, id) {
            rest.insert(0, i);
            return Some(rest);
        }
    }
    None
}

/// Путь к контейнеру: пустой для корня.
fn container_path(body: &[Ce], id: Option<CeId>) -> Option<Vec<usize>> {
    match id {
        None => Some(Vec::new()),
        Some(id) => find_path(body, id),
    }
}

fn children_mut<'a>(body: &'a mut Vec<Ce>, path: &[usize]) -> Result<&'a mut Vec<Ce>, EditError> {
    let mut cur = body;
    for &i in path {
        match cur.get_mut(i) {
            Some(c) => cur = &mut c.children,
            None => return Err(EditError::BadPath),
        }
    }
    Ok(cur)
}

fn node_at<'a>(body: &'a [Ce], path: &[usize]) -> Option<&'a Ce> {
    let (&first, rest) = path.split_first()?;
    let mut cur = body.get(first)?;
    for &i in rest {
        cur = cur.children.get(i)?;
    }
    Some(cur)
}

/// Находит СЕ в основном дереве; возвращает путь к её родителю и индекс СЕ в нём.
fn locate(doc: &Document, id: CeId, up: usize) -> Result<(Vec<usize>, usize), EditError> {
    let path = find_path(&doc.body, id).ok_or(EditError::NotFound(id))?;
    if path.len() < up {
        return Err(EditError::TopLevel);
    }
    let (scope, tail) = path.split_at(path.len() - up);
    let first = tail.first().copied().ok_or(EditError::BadPath)?;
    Ok((scope.to_vec(), first))
}

/// Выполнить правку в контейнере `scope` с откатом при недопустимом результате. Если
/// правка сделала листом первого раздела другую СЕ (абзац из наименования), `starts_at`
/// первого раздела переносится на первый лист (ADR-0006 «Последствия»).
fn run(
    doc: &mut Document,
    scope: Vec<usize>,
    f: impl FnOnce(&mut Vec<Ce>, Option<CeKind>) -> Result<Option<CeId>, EditError>,
) -> Result<EditUndo, EditError> {
    let scope_ce = node_at(&doc.body, &scope);
    let scope_id = scope_ce.map(|c| c.id);
    let scope_kind = scope_ce.map(|c| c.kind);
    let sections_before = doc.sections.clone();
    let slot = children_mut(&mut doc.body, &scope)?;
    let snapshot = slot.clone();
    let unrecognized = match f(slot, scope_kind) {
        Ok(u) => u,
        Err(e) => {
            *children_mut(&mut doc.body, &scope)? = snapshot;
            return Err(e);
        }
    };
    let first_leaf = doc.section_leaves().first().map(|c| c.id);
    if let (Some(first), Some(s)) = (first_leaf, doc.sections.first_mut()) {
        s.starts_at = first;
    }
    if let Err(errs) = doc.validate() {
        *children_mut(&mut doc.body, &scope)? = snapshot;
        doc.sections = sections_before;
        return Err(EditError::Invalid(errs));
    }
    let expect = children_mut(&mut doc.body, &scope)?.clone();
    Ok(EditUndo {
        scope: scope_id,
        restore: snapshot,
        expect,
        sections_restore: sections_before,
        sections_expect: doc.sections.clone(),
        unrecognized,
    })
}

fn is_numbered(k: CeKind) -> bool {
    matches!(k, CeKind::Section | CeKind::Point | CeKind::Subpoint)
}

fn get(v: &[Ce], i: usize) -> Result<&Ce, EditError> {
    v.get(i).ok_or(EditError::BadPath)
}

/// Что можно переносить по уровням: СЕ с номером и листья.
fn movable(k: CeKind) -> Result<(), EditError> {
    if is_numbered(k) || matches!(k, CeKind::Paragraph | CeKind::Table) {
        Ok(())
    } else {
        Err(EditError::Unsupported(k))
    }
}

/// Вид СЕ после переноса в контейнер вида `into`: `point` и `subpoint` взаимозаменяемы.
fn adapt_kind(kind: CeKind, into: Option<CeKind>) -> CeKind {
    match (kind, into) {
        (CeKind::Point | CeKind::Subpoint, Some(CeKind::Point | CeKind::Subpoint)) => {
            CeKind::Subpoint
        }
        (CeKind::Point | CeKind::Subpoint, Some(CeKind::Section | CeKind::Appendix) | None) => {
            CeKind::Point
        }
        (k, _) => k,
    }
}

fn indent(v: &mut Vec<Ce>, i: usize) -> Result<(), EditError> {
    movable(get(v, i)?.kind)?;
    let prev_kind = match i.checked_sub(1).and_then(|p| v.get(p)) {
        Some(p) => p.kind,
        None => return Err(EditError::NoPreviousSibling),
    };
    if !is_numbered(prev_kind) {
        return Err(EditError::NoContainer);
    }
    let mut node = v.remove(i);
    node.kind = adapt_kind(node.kind, Some(prev_kind));
    match v.get_mut(i - 1) {
        Some(prev) => prev.children.push(node),
        None => return Err(EditError::NoPreviousSibling),
    }
    Ok(())
}

/// `parent` — индекс родителя в контейнере `v`, `k` — индекс СЕ в родителе. Следующие за
/// СЕ соседи становятся её потомками.
fn outdent(
    v: &mut Vec<Ce>,
    scope_kind: Option<CeKind>,
    parent: usize,
    k: usize,
) -> Result<(), EditError> {
    let parent_kind = get(v, parent)?.kind;
    if !is_numbered(parent_kind) {
        return Err(EditError::Unsupported(parent_kind));
    }
    let Some(parent_ce) = v.get_mut(parent) else {
        return Err(EditError::BadPath);
    };
    if k >= parent_ce.children.len() {
        return Err(EditError::BadPath);
    }
    let followers = parent_ce.children.split_off(k + 1);
    let Some(mut node) = parent_ce.children.pop() else {
        return Err(EditError::BadPath);
    };
    movable(node.kind)?;
    if !followers.is_empty() && node.is_section_leaf() {
        // Абзац или таблица не принимают потомков, а вынос без хвоста поменял бы порядок текста.
        return Err(EditError::NotLastChild);
    }
    node.kind = adapt_kind(node.kind, scope_kind);
    for mut f in followers {
        f.kind = adapt_kind(f.kind, Some(node.kind));
        node.children.push(f);
    }
    v.insert(parent + 1, node);
    Ok(())
}

/// Слияние: содержимое `v[i]` — в конец `v[i - 1]`. Наименование раздела становится первым
/// переносимым абзацем, чтобы текст не пропал; пункты и подпункты приводятся к виду
/// принимающей СЕ.
fn merge(v: &mut Vec<Ce>, i: usize, ids: &mut dyn IdSource) -> Result<(), EditError> {
    let node = get(v, i)?;
    if !is_numbered(node.kind) {
        return Err(EditError::Unsupported(node.kind));
    }
    let Some(prev) = i.checked_sub(1).and_then(|p| v.get(p)) else {
        return Err(EditError::NoPreviousSibling);
    };
    if !is_numbered(prev.kind) {
        return Err(EditError::NoContainer);
    }
    if node.status != prev.status || node.changed_by != prev.changed_by {
        return Err(EditError::StatusMismatch);
    }
    let prev_kind = prev.kind;
    let node = v.remove(i);
    let mut moved = Vec::with_capacity(node.children.len() + 1);
    if let Some(h) = node.heading.filter(|h| !h.is_empty()) {
        moved.push(Ce::paragraph(ids.next_id(), h));
    }
    for mut c in node.children {
        c.kind = adapt_kind(c.kind, Some(prev_kind));
        moved.push(c);
    }
    match v.get_mut(i - 1) {
        Some(prev) => prev.children.extend(moved),
        None => return Err(EditError::NoPreviousSibling),
    }
    Ok(())
}

/// Вид новой СЕ «как у соседей»: ближайший предыдущий (иначе следующий) пронумерованный
/// сосед; сосед-раздел даёт пункт (абзац не становится разделом без наименования); без
/// соседей — по родителю (внутри пункта — подпункт, иначе пункт).
fn neighbour_kind(v: &[Ce], i: usize, parent: Option<CeKind>) -> CeKind {
    let before = v.iter().take(i).rev().find(|c| is_numbered(c.kind));
    let after = v.iter().skip(i + 1).find(|c| is_numbered(c.kind));
    match before.or(after) {
        Some(c) if c.kind == CeKind::Section => CeKind::Point,
        Some(c) => c.kind,
        None => match parent {
            Some(CeKind::Point | CeKind::Subpoint) => CeKind::Subpoint,
            _ => CeKind::Point,
        },
    }
}

fn split_out(doc: &mut Document, id: CeId, ids: &mut dyn IdSource) -> Result<EditUndo, EditError> {
    let (scope, i) = locate(doc, id, 1)?;
    let parent = node_at(&doc.body, &scope).map(|c| c.kind);
    if !matches!(
        parent,
        None | Some(CeKind::Section | CeKind::Point | CeKind::Subpoint | CeKind::Appendix)
    ) {
        return Err(EditError::Unsupported(parent.unwrap_or(CeKind::Other)));
    }
    let slot = children_mut(&mut doc.body, &scope)?;
    let node_kind = get(slot, i)?.kind;
    if node_kind != CeKind::Paragraph {
        return Err(EditError::Unsupported(node_kind));
    }
    if i == 0 && matches!(parent, Some(CeKind::Point | CeKind::Subpoint)) {
        return Err(EditError::FirstParagraph);
    }
    let candidate = neighbour_kind(slot, i, parent);
    let wrapper = ids.next_id();
    let mut last_err = EditError::BadPath;
    for kind in [candidate, CeKind::Other] {
        let res = run(doc, scope.clone(), |v, _| {
            if i >= v.len() {
                return Err(EditError::BadPath);
            }
            let para = v.remove(i);
            v.insert(i, Ce::with_children(wrapper, kind, vec![para]));
            Ok((kind == CeKind::Other).then_some(wrapper))
        });
        match res {
            Ok(u) => return Ok(u),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ce::CeStatus;
    use crate::ids::SeqIds;
    use crate::inline::Inline;
    use proptest::prelude::*;

    fn para(ids: &mut SeqIds, t: &str) -> Ce {
        Ce::paragraph(ids.next_id(), vec![Inline::text(t)])
    }

    fn node(ids: &mut SeqIds, kind: CeKind, t: &str, rest: Vec<Ce>) -> Ce {
        let id = ids.next_id();
        let mut ch = vec![para(ids, t)];
        ch.extend(rest);
        Ce::with_children(id, kind, ch)
    }

    fn section(ids: &mut SeqIds, heading: &str, ch: Vec<Ce>) -> Ce {
        let mut s = Ce::with_children(ids.next_id(), CeKind::Section, ch);
        s.heading = Some(vec![Inline::text(heading)]);
        s
    }

    fn doc(body: Vec<Ce>) -> Document {
        let mut d = Document::new();
        d.body = body;
        if let Some(first) = d.section_leaves().first().map(|c| c.id) {
            d.sections.push(crate::document::SectionSetup {
                starts_at: first,
                page: crate::document::PageSetup::gost_a4(),
                title_page: false,
                headers: Default::default(),
                footers: Default::default(),
            });
        }
        d
    }

    /// Текст в порядке обхода: наименование, затем содержимое.
    fn texts(d: &Document) -> Vec<String> {
        fn inl(items: &[Inline]) -> String {
            items
                .iter()
                .map(|i| match i {
                    Inline::Text { text, .. } => text.as_str(),
                    _ => "",
                })
                .collect()
        }
        fn rec(c: &Ce, out: &mut Vec<String>) {
            if let Some(h) = &c.heading {
                out.push(inl(h));
            }
            if let Some(t) = &c.content {
                out.push(inl(t));
            }
            for ch in &c.children {
                rec(ch, out);
            }
        }
        let mut out = Vec::new();
        for c in &d.body {
            rec(c, &mut out);
        }
        out
    }

    /// Три пункта, у второго — подпункт.
    fn sample() -> (Document, SeqIds) {
        let mut ids = SeqIds::new();
        let sub = node(&mut ids, CeKind::Subpoint, "п2а", vec![]);
        let p1 = node(&mut ids, CeKind::Point, "п1", vec![]);
        let p2 = node(&mut ids, CeKind::Point, "п2", vec![sub]);
        let p3 = node(&mut ids, CeKind::Point, "п3", vec![]);
        (doc(vec![p1, p2, p3]), ids)
    }

    fn check_roundtrip(d: &mut Document, op: &StructureEdit, ids: &mut SeqIds) -> EditUndo {
        let before = d.clone();
        let t0 = texts(d);
        let u = apply(d, op, ids).unwrap();
        assert_eq!(d.validate(), Ok(()));
        assert_eq!(texts(d), t0);
        assert_ne!(*d, before);
        let after = d.clone();
        let redo = u.clone().undo(d).unwrap();
        assert_eq!(*d, before);
        redo.undo(d).unwrap();
        assert_eq!(*d, after);
        u
    }

    #[test]
    fn indent_point_becomes_subpoint_of_previous() {
        let (mut d, mut ids) = sample();
        let id = d.body[1].id;
        check_roundtrip(&mut d, &StructureEdit::Indent { id }, &mut ids);
        assert_eq!(d.body.len(), 2);
        let last = d.body[0].children.last().unwrap();
        assert_eq!((last.id, last.kind), (id, CeKind::Subpoint));
        assert_eq!(last.children.len(), 2, "подпункт 2а остался внутри");
    }

    #[test]
    fn indent_section_into_previous_section() {
        let mut ids = SeqIds::new();
        let a = section(&mut ids, "А", vec![]);
        let b = section(&mut ids, "Б", vec![]);
        let bid = b.id;
        let mut d = doc(vec![a, b]);
        check_roundtrip(&mut d, &StructureEdit::Indent { id: bid }, &mut ids);
        assert_eq!(d.body[0].children[0].id, bid);
    }

    #[test]
    fn outdent_subpoint_becomes_point_after_parent() {
        let (mut d, mut ids) = sample();
        let sub = d.body[1].children[1].id;
        let parent = d.body[1].id;
        check_roundtrip(&mut d, &StructureEdit::Outdent { id: sub }, &mut ids);
        assert_eq!(d.body[1].id, parent);
        assert_eq!((d.body[2].id, d.body[2].kind), (sub, CeKind::Point));
    }

    #[test]
    fn indent_outdent_numbers_untouched() {
        use crate::ce::{CeNumber, NumberFormat, NumberSeparator, NumberSource, NumberSuffix};
        let (mut d, mut ids) = sample();
        let n = CeNumber {
            text: "2".to_owned(),
            format: NumberFormat::Decimal,
            suffix: NumberSuffix::Dot,
            insert_style: None,
            insert_base_format: None,
            separator: NumberSeparator::Tab,
            run_props: None,
            word: None,
            source: NumberSource::Manual,
        };
        d.body[1].number = Some(n.clone());
        let id = d.body[1].id;
        apply(&mut d, &StructureEdit::Indent { id }, &mut ids).unwrap();
        assert_eq!(d.body[0].children.last().unwrap().number, Some(n));
    }

    #[test]
    fn outdent_adopts_following_siblings() {
        let mut ids = SeqIds::new();
        let s1 = node(&mut ids, CeKind::Subpoint, "а", vec![]);
        let s2 = node(&mut ids, CeKind::Subpoint, "б", vec![]);
        let (id1, id2) = (s1.id, s2.id);
        let p = node(&mut ids, CeKind::Point, "п", vec![s1, s2]);
        let mut d = doc(vec![p]);
        check_roundtrip(&mut d, &StructureEdit::Outdent { id: id1 }, &mut ids);
        assert_eq!(d.body.len(), 2);
        assert_eq!((d.body[1].id, d.body[1].kind), (id1, CeKind::Point));
        let adopted = d.body[1].children.last().unwrap();
        assert_eq!((adopted.id, adopted.kind), (id2, CeKind::Subpoint));
        assert_eq!(d.body[0].children.len(), 1);
    }

    #[test]
    fn undo_stale_after_other_edit() {
        let (mut d, mut ids) = sample();
        let id = d.body[1].id;
        let u = apply(&mut d, &StructureEdit::Indent { id }, &mut ids).unwrap();
        let id2 = d.body[1].id;
        let u2 = apply(&mut d, &StructureEdit::Indent { id: id2 }, &mut ids).unwrap();
        let snapshot = d.clone();
        // Первая правка отменяется раньше второй: контейнер изменён.
        assert_eq!(u.undo(&mut d).map_err(|r| r.error), Err(EditError::Stale));
        assert_eq!(d, snapshot);
        let redo = u2.undo(&mut d).unwrap();
        assert_ne!(d, snapshot);
        redo.undo(&mut d).unwrap();
        assert_eq!(d, snapshot);
    }

    #[test]
    fn merge_adapts_moved_children_kinds() {
        let mut ids = SeqIds::new();
        let sub = node(&mut ids, CeKind::Subpoint, "а", vec![]);
        let sid = sub.id;
        let pt = node(&mut ids, CeKind::Point, "п", vec![sub]);
        let ptid = pt.id;
        let pa = para(&mut ids, "текст");
        let s1 = section(&mut ids, "Раздел", vec![pa]);
        let mut d = doc(vec![s1, pt]);
        // Пункт после раздела сливается с ним: подпункт становится пунктом раздела.
        let before = d.clone();
        let _ = apply(
            &mut d,
            &StructureEdit::MergeIntoPrevious { id: ptid },
            &mut ids,
        )
        .unwrap();
        let moved = d.body[0].children.iter().find(|c| c.id == sid).unwrap();
        assert_eq!(moved.kind, CeKind::Point);
        assert_ne!(d, before);
        assert_eq!(d.validate(), Ok(()));
    }

    #[test]
    fn merge_refused_when_referenced() {
        let (mut d, mut ids) = sample();
        let target = d.body[1].id;
        d.body[2].children[0].content = Some(vec![Inline::CeRef { id: target }]);
        assert_eq!(d.validate(), Ok(()));
        let before = d.clone();
        assert_eq!(
            apply(
                &mut d,
                &StructureEdit::MergeIntoPrevious { id: target },
                &mut ids
            ),
            Err(EditError::HasReferences(target))
        );
        assert_eq!(d, before);
    }

    #[test]
    fn merge_moves_first_section_start() {
        // Первый лист документа — абзац из наименования первого раздела (раздел без
        // потомков перед пунктом): после слияния `starts_at` указывает на новый абзац.
        let mut ids = SeqIds::new();
        let a = section(&mut ids, "А", vec![]);
        let b = section(&mut ids, "Б", vec![]);
        let tail = para(&mut ids, "хвост");
        let (bid, tid) = (b.id, tail.id);
        let mut b = b;
        b.children = vec![tail];
        let mut d = doc(vec![a, b]);
        assert_eq!(d.sections[0].starts_at, tid);
        let u = apply(
            &mut d,
            &StructureEdit::MergeIntoPrevious { id: bid },
            &mut ids,
        )
        .unwrap();
        let first = d.section_leaves()[0].id;
        assert_ne!(first, tid, "первым листом стал абзац наименования «Б»");
        assert_eq!(d.sections[0].starts_at, first);
        assert_eq!(d.validate(), Ok(()));
        let redo = u.undo(&mut d).unwrap();
        assert_eq!(d.sections[0].starts_at, tid);
        redo.undo(&mut d).unwrap();
        assert_eq!(d.sections[0].starts_at, first);
    }

    #[test]
    fn split_out_next_to_section_gives_point() {
        let mut ids = SeqIds::new();
        let s = section(&mut ids, "Раздел", vec![]);
        let extra = para(&mut ids, "доп");
        let eid = extra.id;
        let mut d = doc(vec![s, extra]);
        check_roundtrip(&mut d, &StructureEdit::SplitOut { id: eid }, &mut ids);
        assert_eq!(d.body[1].kind, CeKind::Point);
    }

    #[test]
    fn redo_keeps_unrecognized() {
        let mut ids = SeqIds::new();
        let extra = para(&mut ids, "доп");
        let eid = extra.id;
        let mut inner = node(&mut ids, CeKind::Subpoint, "4", vec![extra]);
        for t in ["3", "2", "1"] {
            inner = node(&mut ids, CeKind::Subpoint, t, vec![inner]);
        }
        let p = node(&mut ids, CeKind::Point, "п", vec![inner]);
        let mut d = doc(vec![p]);
        let u = apply(&mut d, &StructureEdit::SplitOut { id: eid }, &mut ids).unwrap();
        let w = u.unrecognized;
        assert!(w.is_some());
        let redo = u.undo(&mut d).unwrap();
        assert_eq!(redo.unrecognized, w);
    }

    #[test]
    fn bad_path_is_not_top_level() {
        assert_eq!(get(&[], 0).map(|c| c.id), Err(EditError::BadPath));
        let mut body = Vec::new();
        assert_eq!(
            children_mut(&mut body, &[3]).err(),
            Some(EditError::BadPath)
        );
    }

    #[test]
    fn merge_moves_children_into_previous() {
        let (mut d, mut ids) = sample();
        let id = d.body[1].id;
        let first_para = d.body[1].children[0].id;
        check_roundtrip(&mut d, &StructureEdit::MergeIntoPrevious { id }, &mut ids);
        assert_eq!(d.body.len(), 2);
        let kids = &d.body[0].children;
        assert_eq!(kids.len(), 3);
        assert_eq!(kids[1].id, first_para, "UUID абзаца сохранён");
        assert_eq!(kids[2].kind, CeKind::Subpoint);
    }

    #[test]
    fn merge_section_heading_becomes_paragraph() {
        let mut ids = SeqIds::new();
        let pa = para(&mut ids, "текст А");
        let a = section(&mut ids, "А", vec![pa]);
        let pb = para(&mut ids, "текст Б");
        let b = section(&mut ids, "Б", vec![pb]);
        let bid = b.id;
        let mut d = doc(vec![a, b]);
        check_roundtrip(
            &mut d,
            &StructureEdit::MergeIntoPrevious { id: bid },
            &mut ids,
        );
        assert_eq!(d.body[0].children.len(), 3);
    }

    #[test]
    fn merge_refused_cases() {
        let (mut d, mut ids) = sample();
        let before = d.clone();
        let first = d.body[0].id;
        assert_eq!(
            apply(
                &mut d,
                &StructureEdit::MergeIntoPrevious { id: first },
                &mut ids
            ),
            Err(EditError::NoPreviousSibling)
        );
        let para_id = d.body[0].children[0].id;
        assert!(matches!(
            apply(
                &mut d,
                &StructureEdit::MergeIntoPrevious { id: para_id },
                &mut ids
            ),
            Err(EditError::Unsupported(CeKind::Paragraph))
        ));
        d.body[2].status = CeStatus::Repealed;
        let third = d.body[2].id;
        let r = apply(
            &mut d,
            &StructureEdit::MergeIntoPrevious { id: third },
            &mut ids,
        );
        assert_eq!(r, Err(EditError::StatusMismatch));
        d.body[2].status = CeStatus::Active;
        assert_eq!(d, before);
    }

    #[test]
    fn split_out_uses_neighbour_kind() {
        let mut ids = SeqIds::new();
        let extra = para(&mut ids, "доп");
        let eid = extra.id;
        let s = node(&mut ids, CeKind::Subpoint, "а", vec![]);
        let p = node(&mut ids, CeKind::Point, "п", vec![s, extra]);
        let mut d = doc(vec![p]);
        let u = check_roundtrip(&mut d, &StructureEdit::SplitOut { id: eid }, &mut ids);
        assert_eq!(u.unrecognized, None);
        let wrapped = &d.body[0].children[2];
        assert_eq!(wrapped.kind, CeKind::Subpoint);
        assert_eq!(wrapped.children[0].id, eid);
    }

    #[test]
    fn split_out_without_neighbours_by_parent() {
        let mut ids = SeqIds::new();
        let extra = para(&mut ids, "доп");
        let eid = extra.id;
        let p = node(&mut ids, CeKind::Point, "п", vec![extra]);
        let top = para(&mut ids, "верх");
        let tid = top.id;
        let mut d = doc(vec![p, top]);
        check_roundtrip(&mut d, &StructureEdit::SplitOut { id: eid }, &mut ids);
        assert_eq!(d.body[0].children[1].kind, CeKind::Subpoint);
        check_roundtrip(&mut d, &StructureEdit::SplitOut { id: tid }, &mut ids);
        assert_eq!(d.body[1].kind, CeKind::Point);
    }

    #[test]
    fn split_out_falls_back_to_other_with_flag() {
        // Подпункты глубиной 4 — ещё один уровень недопустим.
        let mut ids = SeqIds::new();
        let extra = para(&mut ids, "доп");
        let eid = extra.id;
        let mut inner = node(&mut ids, CeKind::Subpoint, "4", vec![extra]);
        for t in ["3", "2", "1"] {
            inner = node(&mut ids, CeKind::Subpoint, t, vec![inner]);
        }
        let p = node(&mut ids, CeKind::Point, "п", vec![inner]);
        let mut d = doc(vec![p]);
        assert_eq!(d.validate(), Ok(()));
        let u = check_roundtrip(&mut d, &StructureEdit::SplitOut { id: eid }, &mut ids);
        let w = u.unrecognized.unwrap();
        let mut found = false;
        d.walk(&mut |c, _| found |= c.id == w && c.kind == CeKind::Other);
        assert!(found);
    }

    #[test]
    fn split_out_refused_cases() {
        let (mut d, mut ids) = sample();
        let before = d.clone();
        let first_para = d.body[0].children[0].id;
        assert_eq!(
            apply(
                &mut d,
                &StructureEdit::SplitOut { id: first_para },
                &mut ids
            ),
            Err(EditError::FirstParagraph)
        );
        let point = d.body[0].id;
        assert!(matches!(
            apply(&mut d, &StructureEdit::SplitOut { id: point }, &mut ids),
            Err(EditError::Unsupported(CeKind::Point))
        ));
        assert_eq!(d, before);
    }

    #[test]
    fn indent_outdent_refused_cases() {
        let (mut d, mut ids) = sample();
        let before = d.clone();
        let first = d.body[0].id;
        assert_eq!(
            apply(&mut d, &StructureEdit::Indent { id: first }, &mut ids),
            Err(EditError::NoPreviousSibling)
        );
        assert_eq!(
            apply(&mut d, &StructureEdit::Outdent { id: first }, &mut ids),
            Err(EditError::TopLevel)
        );
        // Первый абзац пункта: предыдущего соседа нет.
        let p = d.body[0].children[0].id;
        assert_eq!(
            apply(&mut d, &StructureEdit::Indent { id: p }, &mut ids),
            Err(EditError::NoPreviousSibling)
        );
        // Вынос единственного абзаца оставил бы пункт без текста — недопустимо.
        assert!(matches!(
            apply(&mut d, &StructureEdit::Outdent { id: p }, &mut ids),
            Err(EditError::Invalid(_))
        ));
        let missing = SeqIds::starting_at(9999).next_id();
        assert_eq!(
            apply(&mut d, &StructureEdit::Indent { id: missing }, &mut ids),
            Err(EditError::NotFound(missing))
        );
        assert_eq!(d, before);
    }

    // --- Генератор допустимых деревьев (по построению) ---------------------------------

    /// Источник «случайных» чисел из байтов, которые выбирает proptest.
    struct Src<'a> {
        bytes: &'a [u8],
        at: usize,
    }

    impl Src<'_> {
        fn next(&mut self, n: usize) -> usize {
            let b = self.bytes.get(self.at).copied().unwrap_or(0);
            self.at += 1;
            usize::from(b) % n.max(1)
        }
    }

    struct Gen<'a> {
        src: Src<'a>,
        ids: SeqIds,
        n: u32,
    }

    impl Gen<'_> {
        fn text(&mut self, p: &str) -> String {
            self.n += 1;
            format!("{p}{}", self.n)
        }

        fn para(&mut self) -> Ce {
            let t = self.text("т");
            para(&mut self.ids, &t)
        }

        fn table(&mut self) -> Ce {
            use crate::ce::Cell;
            let cols = 1 + self.src.next(3);
            let mut kids = Vec::new();
            for _ in 0..cols {
                let mut c = Ce::new(self.ids.next_id(), CeKind::TableColumn);
                c.width = Some(1_000_000);
                kids.push(c);
            }
            for _ in 0..1 + self.src.next(2) {
                let mut row = Ce::new(self.ids.next_id(), CeKind::TableRow);
                let cells = (0..cols)
                    .map(|_| Cell {
                        grid_span: 1,
                        v_merge: None,
                        content: vec![self.para()],
                    })
                    .collect();
                row.cells = Some(cells);
                kids.push(row);
            }
            Ce::with_children(self.ids.next_id(), CeKind::Table, kids)
        }

        fn decorate(&mut self, c: &mut Ce) {
            match self.src.next(8) {
                0 => c.status = crate::ce::CeStatus::Repealed,
                1 => c.status = crate::ce::CeStatus::Excluded,
                _ => {}
            }
            if self.src.next(8) == 0 {
                c.changed_by = Some(crate::ce::DocRef {
                    doc_id: format!("doc{}", self.src.next(2)),
                    label: "изм.".to_owned(),
                });
            }
        }

        /// Потомки контейнера вида `parent` (None — корень или приложение).
        fn children(&mut self, parent: Option<CeKind>, sd: u32, sub: u32, depth: u32) -> Vec<Ce> {
            let mut out = Vec::new();
            let in_point = matches!(parent, Some(CeKind::Point | CeKind::Subpoint));
            if in_point {
                out.push(self.para());
            }
            let count = 1 + self.src.next(5);
            for _ in 0..count {
                let c = self.src.next(12);
                let ce = match c {
                    0..=3 if depth < 5 => {
                        if in_point {
                            if sub < 4 {
                                self.numbered(CeKind::Subpoint, sd, sub + 1, depth)
                            } else {
                                self.para()
                            }
                        } else if c == 0 && sd < 4 {
                            self.numbered(CeKind::Section, sd + 1, sub, depth)
                        } else {
                            self.numbered(CeKind::Point, sd, sub, depth)
                        }
                    }
                    4 if depth < 5 && !in_point && sd < 4 => {
                        self.numbered(CeKind::Section, sd + 1, sub, depth)
                    }
                    5 => self.table(),
                    6 => {
                        let p = self.para();
                        Ce::with_children(self.ids.next_id(), CeKind::Other, vec![p])
                    }
                    _ => self.para(),
                };
                out.push(ce);
            }
            out
        }

        fn numbered(&mut self, kind: CeKind, sd: u32, sub: u32, depth: u32) -> Ce {
            let kids = self.children(Some(kind), sd, sub, depth + 1);
            let mut c = Ce::with_children(self.ids.next_id(), kind, kids);
            if kind == CeKind::Section {
                let h = self.text("н");
                c.heading = Some(vec![Inline::text(h)]);
            }
            self.decorate(&mut c);
            c
        }

        fn main_part(&mut self, in_appendix: bool) -> Vec<Ce> {
            let mut body = self.children(None, 0, 0, u32::from(in_appendix));
            if body.is_empty() {
                body.push(self.para());
            }
            body
        }

        fn document(&mut self) -> Document {
            let mut body = Vec::new();
            if self.src.next(3) == 0 {
                let p = self.para();
                body.push(Ce::with_children(
                    self.ids.next_id(),
                    CeKind::Title,
                    vec![p],
                ));
            }
            body.extend(self.main_part(false));
            if self.src.next(3) == 0 {
                let p = self.para();
                body.push(Ce::with_children(
                    self.ids.next_id(),
                    CeKind::Signatures,
                    vec![p],
                ));
            }
            for _ in 0..self.src.next(3) {
                let kids = self.main_part(true);
                let mut a = Ce::with_children(self.ids.next_id(), CeKind::Appendix, kids);
                let h = self.text("пр");
                a.heading = Some(vec![Inline::text(h)]);
                body.push(a);
            }
            let mut d = Document::new();
            d.body = body;
            let leaves: Vec<CeId> = d.section_leaves().iter().map(|c| c.id).collect();
            let mut picks = vec![0usize];
            for _ in 0..self.src.next(3) {
                picks.push(self.src.next(leaves.len()));
            }
            picks.sort_unstable();
            picks.dedup();
            for i in picks {
                if let Some(&starts_at) = leaves.get(i) {
                    d.sections.push(crate::document::SectionSetup {
                        starts_at,
                        page: crate::document::PageSetup::gost_a4(),
                        title_page: false,
                        headers: Default::default(),
                        footers: Default::default(),
                    });
                }
            }
            d
        }
    }

    fn pick(d: &Document, op: u8, ix: usize) -> CeId {
        let mut cands = Vec::new();
        let mut all = Vec::new();
        d.walk(&mut |c, place| {
            if place.in_cell {
                return;
            }
            all.push(c.id);
            let good = match op {
                3 => c.kind == CeKind::Paragraph,
                2 => is_numbered(c.kind),
                _ => movable(c.kind).is_ok(),
            };
            if good {
                cands.push(c.id);
            }
        });
        let list = if cands.is_empty() { &all } else { &cands };
        list[ix % list.len()]
    }

    /// Один прогон: допустимое дерево, последовательность правок, проверка свойств.
    /// Возвращает (успешных правок, всего).
    fn run_case(seed: &[u8], ops: &[(u8, usize)]) -> Result<(usize, usize), TestCaseError> {
        let mut g = Gen {
            src: Src { bytes: seed, at: 0 },
            ids: SeqIds::new(),
            n: 0,
        };
        let mut d = g.document();
        // Генератор строит допустимые деревья; проверка — страховка.
        prop_assert_eq!(d.validate(), Ok(()));
        let mut ids = g.ids;
        let mut stack = Vec::new();
        let mut ok = 0;
        for &(k, ix) in ops {
            let id = pick(&d, k, ix);
            let op = match k {
                0 => StructureEdit::Indent { id },
                1 => StructureEdit::Outdent { id },
                2 => StructureEdit::MergeIntoPrevious { id },
                _ => StructureEdit::SplitOut { id },
            };
            let before = d.clone();
            let t0 = texts(&d);
            match apply(&mut d, &op, &mut ids) {
                Ok(u) => {
                    ok += 1;
                    prop_assert_eq!(d.validate(), Ok(()));
                    prop_assert_eq!(texts(&d), t0);
                    let after = d.clone();
                    let redo = u.clone().undo(&mut d).unwrap();
                    prop_assert_eq!(&d, &before);
                    redo.undo(&mut d).unwrap();
                    prop_assert_eq!(&d, &after);
                    stack.push((u, before));
                }
                Err(_) => {
                    prop_assert_eq!(&d, &before)
                }
            }
        }
        // Полная отмена в обратном порядке возвращает исходное дерево.
        while let Some((u, before)) = stack.pop() {
            u.undo(&mut d).unwrap();
            prop_assert_eq!(&d, &before);
        }
        Ok((ok, ops.len()))
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(200))]
        #[test]
        fn random_edits_keep_invariants(
            seed in proptest::collection::vec(any::<u8>(), 64..200),
            ops in proptest::collection::vec((0u8..4, any::<usize>()), 5..30),
        ) {
            run_case(&seed, &ops)?;
        }
    }

    /// Доля успешных правок заметна: генератор не вырождается в сплошные отказы.
    #[test]
    fn generator_gives_noticeable_success_ratio() {
        let (mut ok, mut all) = (0, 0);
        let mut x: u64 = 12345;
        let mut rnd = || {
            x = x
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (x >> 33) as usize
        };
        for _ in 0..200 {
            let seed: Vec<u8> = (0..120).map(|_| (rnd() % 256) as u8).collect();
            let ops: Vec<(u8, usize)> = (0..20).map(|_| ((rnd() % 4) as u8, rnd())).collect();
            let (o, a) = run_case(&seed, &ops).unwrap();
            ok += o;
            all += a;
        }
        eprintln!("успешных правок {ok} из {all}");
        assert!(ok * 4 >= all, "успешных правок {ok} из {all}");
    }

    #[test]
    fn outdent_works_in_every_container_kind() {
        // Корень, раздел и приложение: подпункт и пункт выносятся, не отвергаясь.
        for container in [None, Some(CeKind::Section), Some(CeKind::Appendix)] {
            for inner in [CeKind::Subpoint, CeKind::Point] {
                let mut ids = SeqIds::new();
                let leaf = node(&mut ids, inner, "в", vec![]);
                let lid = leaf.id;
                let mid_kind = match container {
                    // Пункт в разделе/приложении/корне; подпункт — внутри пункта.
                    _ if inner == CeKind::Subpoint => CeKind::Point,
                    _ => CeKind::Section,
                };
                let mut mid = node(&mut ids, mid_kind, "с", vec![leaf]);
                if mid_kind == CeKind::Section {
                    mid.children.remove(0);
                    mid.heading = Some(vec![Inline::text("Р")]);
                    let l = mid.children.len();
                    assert_eq!(l, 1);
                }
                let wrapped = match container {
                    None => vec![mid],
                    Some(CeKind::Section) => vec![section(&mut ids, "О", vec![mid])],
                    Some(_) => {
                        let mut a = Ce::with_children(ids.next_id(), CeKind::Appendix, vec![mid]);
                        a.heading = Some(vec![Inline::text("Пр")]);
                        let p = para(&mut ids, "т");
                        vec![p, a]
                    }
                };
                let mut d = doc(wrapped);
                // Для приложения основная часть — абзац перед ним.
                check_roundtrip(&mut d, &StructureEdit::Outdent { id: lid }, &mut ids);
            }
        }
    }

    #[test]
    fn merge_works_inside_appendix() {
        let mut ids = SeqIds::new();
        let sub = node(&mut ids, CeKind::Subpoint, "а", vec![]);
        let sid = sub.id;
        let p1 = node(&mut ids, CeKind::Point, "1", vec![]);
        let p2 = node(&mut ids, CeKind::Point, "2", vec![sub]);
        let p2id = p2.id;
        let mut a = Ce::with_children(ids.next_id(), CeKind::Appendix, vec![p1, p2]);
        a.heading = Some(vec![Inline::text("Пр")]);
        let main = para(&mut ids, "т");
        let mut d = doc(vec![main, a]);
        check_roundtrip(
            &mut d,
            &StructureEdit::MergeIntoPrevious { id: p2id },
            &mut ids,
        );
        let moved = d.body[1].children[0].children.iter().find(|c| c.id == sid);
        assert_eq!(moved.map(|c| c.kind), Some(CeKind::Subpoint));
        // Раздел из приложения сливается в соседний раздел приложения.
        let mut ids = SeqIds::new();
        let a1 = section(&mut ids, "А", vec![]);
        let b = node(&mut ids, CeKind::Point, "п", vec![]);
        let bid = b.id;
        let mut a1 = a1;
        a1.children.push(b);
        let pb = node(&mut ids, CeKind::Point, "п2", vec![]);
        let pbid = pb.id;
        let mut app = Ce::with_children(ids.next_id(), CeKind::Appendix, vec![a1, pb]);
        app.heading = Some(vec![Inline::text("Пр")]);
        let main = para(&mut ids, "т");
        let mut d = doc(vec![main, app]);
        let _ = bid;
        // Пункт после раздела в приложении: слияние в раздел.
        check_roundtrip(
            &mut d,
            &StructureEdit::MergeIntoPrevious { id: pbid },
            &mut ids,
        );
    }

    #[test]
    fn outdent_leaf_only_without_followers() {
        let mut ids = SeqIds::new();
        let a = para(&mut ids, "а");
        let b = para(&mut ids, "б");
        let aid = a.id;
        let bid = b.id;
        let p = node(&mut ids, CeKind::Point, "п", vec![a, b]);
        let mut d = doc(vec![p]);
        let before = d.clone();
        assert_eq!(
            apply(&mut d, &StructureEdit::Outdent { id: aid }, &mut ids).map(|_| ()),
            Err(EditError::NotLastChild)
        );
        assert_eq!(d, before);
        check_roundtrip(&mut d, &StructureEdit::Outdent { id: bid }, &mut ids);
        assert_eq!(d.body[1].id, bid);
    }

    #[test]
    fn undo_refusal_returns_record() {
        let (mut d, mut ids) = sample();
        let id = d.body[1].id;
        let u = apply(&mut d, &StructureEdit::Indent { id }, &mut ids).unwrap();
        let id2 = d.body[1].id;
        let _ = apply(&mut d, &StructureEdit::Indent { id: id2 }, &mut ids).unwrap();
        let snapshot = d.clone();
        let refused = u.clone().undo(&mut d).unwrap_err();
        assert_eq!(refused.error, EditError::Stale);
        assert_eq!(refused.undo, u);
        assert_eq!(d, snapshot);
    }
}
