//! Структурные правки дерева СЕ (S1-09; IO-5, основа ED-9; ADR-0006 «Последствия»).
//!
//! Операции меняют только положение СЕ в дереве; текст, UUID и номера СЕ остаются как есть.
//! После любой правки вызывается [`Document::validate`]: если дерево стало недопустимым,
//! правка откатывается и возвращается [`EditError::Invalid`].
//!
//! Решения:
//! - **Номера не пересчитываются.** `apply` не вызывает `numbering`: канонические записи
//!   (`CeNumber.text`) остаются как были. Перенумерация — отдельный шаг (разбор, ED-3).
//!   Вид СЕ при смене уровня меняется (`point` ⇄ `subpoint`), номер при этом сохраняется.
//! - Порядок обхода текста не меняется: `outdent` допустим только для последнего потомка
//!   (иначе следующие за ним СЕ оказались бы в тексте после него по-новому).
//! - Данные для отмены — снимок потомков одного контейнера (то, что правка затронула);
//!   `apply` + `undo` возвращают исходное дерево, включая UUID.

use crate::ce::{Ce, CeKind};
use crate::document::Document;
use crate::ids::{CeId, IdSource};
use crate::validate::Invariant;

/// Структурная правка (план этапа 1, раздел 3.3). Остальные операции контракта
/// (`setKind`, `setNumber`, `setCard`, `resolveFinding`) относятся к сеансу проверки
/// импорта (S1-22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StructureEdit {
    /// Сделать СЕ последним потомком предыдущей СЕ того же родителя («понизить уровень»).
    Indent { id: CeId },
    /// Вынести последнего потомка из родителя на его уровень, сразу после родителя.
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
    #[error("вынести можно только последнюю СЕ родителя")]
    NotLastChild,
    #[error("первый абзац пункта или подпункта нельзя выделить в отдельную СЕ")]
    FirstParagraph,
    #[error("статусы или ссылки на изменяющий документ у СЕ различаются")]
    StatusMismatch,
    #[error("после правки дерево недопустимо ({} наруш.)", .0.len())]
    Invalid(Vec<Invariant>),
}

/// Данные для отмены: снимок потомков контейнера, который затронула правка.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditUndo {
    /// Контейнер (`None` — корень документа).
    scope: Option<CeId>,
    children: Vec<Ce>,
    /// Для `splitOut` вида `other`: СЕ, для которой вызывающий создаёт находку PARSE-3.
    pub unrecognized: Option<CeId>,
}

impl EditUndo {
    /// Вернуть дерево к состоянию до правки. Возвращает данные для повтора правки.
    /// Отменять нужно в порядке, обратном применению.
    pub fn undo(self, doc: &mut Document) -> Result<Self, EditError> {
        let path = container_path(&doc.body, self.scope).ok_or_else(|| {
            // Контейнер всегда есть при отмене в обратном порядке; id нужен для сообщения.
            self.scope.map_or(EditError::TopLevel, EditError::NotFound)
        })?;
        let slot = children_mut(&mut doc.body, &path)?;
        let current = std::mem::replace(slot, self.children);
        Ok(Self {
            scope: self.scope,
            children: current,
            unrecognized: None,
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
            let (scope, j) = locate(doc, id, 2)?;
            run(doc, scope, |v, kind| outdent(v, kind, j, id).map(|()| None))
        }
        StructureEdit::MergeIntoPrevious { id } => {
            let (scope, i) = locate(doc, id, 1)?;
            run(doc, scope, |v, _| merge(v, i, ids).map(|()| None))
        }
        StructureEdit::SplitOut { id } => split_out(doc, id, ids),
    }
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
            None => return Err(EditError::TopLevel),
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

/// Находит СЕ; `up` — на сколько уровней выше неё лежит затрагиваемый контейнер
/// (1 — её родитель, 2 — родитель родителя). Возвращает путь к контейнеру и индекс в нём:
/// самой СЕ (`up = 1`) или её родителя (`up = 2`).
fn locate(doc: &Document, id: CeId, up: usize) -> Result<(Vec<usize>, usize), EditError> {
    let path = find_path(&doc.body, id).ok_or(EditError::NotFound(id))?;
    if path.len() < up {
        return Err(EditError::TopLevel);
    }
    let (scope, tail) = path.split_at(path.len() - up);
    let first = tail.first().copied().ok_or(EditError::TopLevel)?;
    Ok((scope.to_vec(), first))
}

/// Выполнить правку в контейнере `scope` с откатом при недопустимом результате.
fn run(
    doc: &mut Document,
    scope: Vec<usize>,
    f: impl FnOnce(&mut Vec<Ce>, Option<CeKind>) -> Result<Option<CeId>, EditError>,
) -> Result<EditUndo, EditError> {
    let scope_ce = node_at(&doc.body, &scope);
    let scope_id = scope_ce.map(|c| c.id);
    let scope_kind = scope_ce.map(|c| c.kind);
    let slot = children_mut(&mut doc.body, &scope)?;
    let snapshot = slot.clone();
    let unrecognized = match f(slot, scope_kind) {
        Ok(u) => u,
        Err(e) => {
            *children_mut(&mut doc.body, &scope)? = snapshot;
            return Err(e);
        }
    };
    if let Err(errs) = doc.validate() {
        *children_mut(&mut doc.body, &scope)? = snapshot;
        return Err(EditError::Invalid(errs));
    }
    Ok(EditUndo {
        scope: scope_id,
        children: snapshot,
        unrecognized,
    })
}

fn is_numbered(k: CeKind) -> bool {
    matches!(k, CeKind::Section | CeKind::Point | CeKind::Subpoint)
}

fn get(v: &[Ce], i: usize) -> Result<&Ce, EditError> {
    v.get(i).ok_or(EditError::TopLevel)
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
        (CeKind::Point | CeKind::Subpoint, Some(CeKind::Section) | None) => CeKind::Point,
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

fn outdent(
    v: &mut Vec<Ce>,
    scope_kind: Option<CeKind>,
    parent: usize,
    id: CeId,
) -> Result<(), EditError> {
    // `parent` — индекс родителя в контейнере `v`; выносится его последний потомок `id`.
    let parent_kind = get(v, parent)?.kind;
    if !is_numbered(parent_kind) {
        return Err(EditError::Unsupported(parent_kind));
    }
    let Some(parent_ce) = v.get_mut(parent) else {
        return Err(EditError::TopLevel);
    };
    let Some(last) = parent_ce.children.last() else {
        return Err(EditError::NotFound(id));
    };
    if last.id != id {
        return Err(EditError::NotLastChild);
    }
    movable(last.kind)?;
    let Some(mut node) = parent_ce.children.pop() else {
        return Err(EditError::NotFound(id));
    };
    node.kind = adapt_kind(node.kind, scope_kind);
    v.insert(parent + 1, node);
    Ok(())
}

/// Слияние: содержимое `v[i]` — в конец `v[i - 1]`. Наименование раздела становится первым
/// переносимым абзацем, чтобы текст не пропал.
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
    let node = v.remove(i);
    let mut moved = Vec::with_capacity(node.children.len() + 1);
    if let Some(h) = node.heading.filter(|h| !h.is_empty()) {
        moved.push(Ce::paragraph(ids.next_id(), h));
    }
    moved.extend(node.children);
    match v.get_mut(i - 1) {
        Some(prev) => prev.children.extend(moved),
        None => return Err(EditError::NoPreviousSibling),
    }
    Ok(())
}

/// Вид новой СЕ «как у соседей»: ближайший предыдущий (иначе следующий) пронумерованный
/// сосед; без соседей — по родителю (внутри пункта — подпункт, иначе пункт).
fn neighbour_kind(v: &[Ce], i: usize, parent: Option<CeKind>) -> CeKind {
    let before = v.iter().take(i).rev().find(|c| is_numbered(c.kind));
    let after = v.iter().skip(i + 1).find(|c| is_numbered(c.kind));
    match before.or(after) {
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
    let mut last_err = EditError::TopLevel;
    for kind in [candidate, CeKind::Other] {
        let res = run(doc, scope.clone(), |v, _| {
            if i >= v.len() {
                return Err(EditError::TopLevel);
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
    fn outdent_not_last_child_refused() {
        let mut ids = SeqIds::new();
        let s1 = node(&mut ids, CeKind::Subpoint, "а", vec![]);
        let s2 = node(&mut ids, CeKind::Subpoint, "б", vec![]);
        let id = s1.id;
        let p = node(&mut ids, CeKind::Point, "п", vec![s1, s2]);
        let mut d = doc(vec![p]);
        let before = d.clone();
        assert_eq!(
            apply(&mut d, &StructureEdit::Outdent { id }, &mut ids),
            Err(EditError::NotLastChild)
        );
        assert_eq!(d, before);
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

    /// Дерево без UUID: (вид, потомки); листья — абзацы.
    #[derive(Debug, Clone)]
    enum Spec {
        Para,
        Node(u8, Vec<Spec>),
    }

    fn spec() -> impl Strategy<Value = Spec> {
        let leaf = Just(Spec::Para);
        leaf.prop_recursive(3, 24, 4, |inner| {
            (0u8..3, proptest::collection::vec(inner, 0..4)).prop_map(|(k, v)| Spec::Node(k, v))
        })
    }

    fn build(s: &Spec, ids: &mut SeqIds, n: &mut u32) -> Ce {
        *n += 1;
        match s {
            Spec::Para => para(ids, &format!("т{n}")),
            Spec::Node(k, ch) => {
                let id = ids.next_id();
                let kids: Vec<Ce> = ch.iter().map(|c| build(c, ids, n)).collect();
                let (kind, head) = match k {
                    0 => (CeKind::Section, true),
                    1 => (CeKind::Point, false),
                    _ => (CeKind::Subpoint, false),
                };
                let mut c = Ce::with_children(id, kind, kids);
                if head {
                    c.heading = Some(vec![Inline::text(format!("н{n}"))]);
                } else {
                    c.children.insert(0, para(ids, &format!("п{n}")));
                }
                c
            }
        }
    }

    fn all_ids(d: &Document) -> Vec<CeId> {
        let mut v = Vec::new();
        d.walk(&mut |c, _| v.push(c.id));
        v
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(200))]
        #[test]
        fn random_edits_keep_invariants(
            specs in proptest::collection::vec(spec(), 1..5),
            ops in proptest::collection::vec((0u8..4, any::<prop::sample::Index>()), 1..12),
        ) {
            let mut ids = SeqIds::new();
            let mut n = 0;
            let body: Vec<Ce> = specs.iter().map(|s| build(s, &mut ids, &mut n)).collect();
            let mut d = doc(body);
            prop_assume!(d.validate().is_ok());
            let mut stack = Vec::new();
            for (k, ix) in ops {
                let all = all_ids(&d);
                let id = all[ix.index(all.len())];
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
                        prop_assert_eq!(d.validate(), Ok(()));
                        prop_assert_eq!(texts(&d), t0);
                        let after = d.clone();
                        let redo = u.clone().undo(&mut d).unwrap();
                        prop_assert_eq!(&d, &before);
                        redo.undo(&mut d).unwrap();
                        prop_assert_eq!(&d, &after);
                        stack.push((u, before));
                    }
                    Err(_) => prop_assert_eq!(&d, &before),
                }
            }
            // Полная отмена в обратном порядке возвращает исходное дерево.
            while let Some((u, before)) = stack.pop() {
                u.undo(&mut d).unwrap();
                prop_assert_eq!(&d, &before);
            }
        }
    }
}
