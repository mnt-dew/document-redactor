//! `settings.xml/w:compat` → `LayoutCompat` (S1-11, ADR-0008, ADR-0001 п. 2).
//!
//! Читаются только `w:doNotExpandShiftReturn` и `w:compatSetting name=compatibilityMode`;
//! прочие флаги совместимости игнорируются без предупреждения (ADR-0008).

use rdk_model::LayoutCompat;

use crate::error::XmlError;
use crate::props::{W_NS, skip_subtree};
use crate::xml::{XmlEvent, XmlReader};

/// Читает параметры совместимости из `word/settings.xml` (декодированный текст).
///
/// # Errors
/// [`XmlError`] чтения; корень не `w:settings` — `Malformed`.
pub fn read_compat(xml: &str) -> Result<LayoutCompat, XmlError> {
    let mut r = XmlReader::new(xml);
    let mut out = LayoutCompat::default();
    match r.next_event()? {
        Some(XmlEvent::Start(e)) if e.is(W_NS, "settings") => {}
        _ => return Err(XmlError::Malformed),
    }
    while let Some(ev) = r.next_event()? {
        match ev {
            XmlEvent::Start(e) if e.is(W_NS, "compat") => read_compat_body(&mut r, &mut out)?,
            XmlEvent::Start(_) => skip_subtree(&mut r)?,
            XmlEvent::End | XmlEvent::Text(_) => {}
        }
    }
    Ok(out)
}

fn read_compat_body(r: &mut XmlReader<'_>, out: &mut LayoutCompat) -> Result<(), XmlError> {
    loop {
        match r.next_event()? {
            None => return Err(XmlError::Malformed),
            Some(XmlEvent::End) => return Ok(()),
            Some(XmlEvent::Text(_)) => {}
            Some(XmlEvent::Start(e)) => {
                if e.is(W_NS, "doNotExpandShiftReturn") {
                    out.do_not_expand_shift_return = !matches!(
                        e.attr(W_NS, "val").map(str::trim),
                        Some("0" | "false" | "off")
                    );
                } else if e.is(W_NS, "compatSetting")
                    && e.attr(W_NS, "name") == Some("compatibilityMode")
                {
                    out.compatibility_mode = e
                        .attr(W_NS, "val")
                        .and_then(|v| v.trim().parse::<u16>().ok());
                }
                skip_subtree(r)?;
            }
        }
    }
}

/// `w:evenAndOddHeaders` в `word/settings.xml`: разные колонтитулы чётных и нечётных страниц
/// (S1-14).
///
/// # Errors
/// [`XmlError`] чтения; корень не `w:settings` — `Malformed`.
pub fn read_even_and_odd_headers(xml: &str) -> Result<bool, XmlError> {
    let mut r = XmlReader::new(xml);
    let mut out = false;
    match r.next_event()? {
        Some(XmlEvent::Start(e)) if e.is(W_NS, "settings") => {}
        _ => return Err(XmlError::Malformed),
    }
    while let Some(ev) = r.next_event()? {
        if let XmlEvent::Start(e) = ev {
            if e.is(W_NS, "evenAndOddHeaders") {
                out = !matches!(
                    e.attr(W_NS, "val").map(str::trim),
                    Some("0" | "false" | "off")
                );
            }
            skip_subtree(&mut r)?;
        }
    }
    Ok(out)
}
