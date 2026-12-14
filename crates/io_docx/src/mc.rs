//! `mc:AlternateContent` (ADR-0008, п. 4 перечня; ADR-0005 п. 8): выбирается первый `mc:Choice`,
//! все префиксы `Requires` которого понятны, иначе `mc:Fallback`. Общий разбор для нумерации
//! (S1-12) и содержимого (S1-13).

use crate::error::XmlError;
use crate::props::{W_NS, skip_subtree};
use crate::xml::{Element, XmlEvent, XmlReader};

/// Пространство имён разметки совместимости.
pub const MC_NS: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

/// Расширения, которые мы понимаем в `mc:Choice/@Requires`: основное пространство `w` и `w14`
/// (Word 2010). Фигуры и графика (`wps`, `wp14`, `a14`…) не понимаются: берётся `Fallback`.
pub(crate) const UNDERSTOOD_NS: [&str; 2] =
    [W_NS, "http://schemas.microsoft.com/office/word/2010/wordml"];

/// Читает `mc:AlternateContent` (после `Start`) до его конца. Для каждого потомка выбранной
/// ветки вызывает `child(reader, element)` — он обязан прочитать элемент до конца; остальные
/// ветки пропускаются.
///
/// # Errors
/// [`XmlError`] чтения или ошибка `child`.
pub fn read_alternate<
    E: From<XmlError>,
    R: FnMut(&mut XmlReader<'_>, &Element) -> Result<(), E>,
>(
    r: &mut XmlReader<'_>,
    mut child: R,
) -> Result<(), E> {
    let mut chosen = false;
    loop {
        match r.next_event().map_err(E::from)? {
            None => return Err(XmlError::Malformed.into()),
            Some(XmlEvent::End) => return Ok(()),
            Some(XmlEvent::Text(_)) => {}
            Some(XmlEvent::Start(e)) => {
                let take = if chosen {
                    false
                } else if e.is(MC_NS, "Choice") {
                    let ok = e.attr("", "Requires").is_some_and(|req| {
                        let mut any = false;
                        let all = req.split_whitespace().all(|p| {
                            any = true;
                            r.lookup_prefix(p)
                                .is_some_and(|u| UNDERSTOOD_NS.contains(&u))
                        });
                        any && all
                    });
                    chosen = ok;
                    ok
                } else if e.is(MC_NS, "Fallback") {
                    chosen = true;
                    true
                } else {
                    false
                };
                if take {
                    loop {
                        match r.next_event().map_err(E::from)? {
                            None => return Err(XmlError::Malformed.into()),
                            Some(XmlEvent::End) => break,
                            Some(XmlEvent::Text(_)) => {}
                            Some(XmlEvent::Start(c)) => child(r, &c)?,
                        }
                    }
                } else {
                    // Непринятая ветка: `mc:MustUnderstand` внутри неё не проверяется.
                    r.set_must_understand_check(false);
                    let res = skip_subtree(r);
                    r.set_must_understand_check(true);
                    res.map_err(E::from)?;
                }
            }
        }
    }
}
