//! Безопасное потоковое чтение XML (ADR-0005 п. 1, 4, 6).
//!
//! Поверх `quick-xml::Reader` (события, без serde). Правила:
//! - `<!DOCTYPE` — отказ (нет внешних сущностей и «миллиарда смехов»);
//! - раскрываются только пять стандартных сущностей и числовые ссылки;
//! - символы вне `Char` XML 1.0 удаляются и считаются (`invalid_chars_removed`);
//! - кодировка UTF-8 или UTF-16 (по BOM); иная — `unsupported_format`;
//! - лимиты: глубина ≤ 256, атрибутов ≤ 128, значение ≤ 64 КБ, текстовый узел ≤ 4 МБ;
//!   разбор не рекурсивен, поэтому глубина 10 000 не переполняет стек;
//! - имена сопоставляются по URI пространства имён; URI Strict OOXML (`purl.oclc.org`)
//!   переводятся в Transitional (ADR-0008, п. 4).

use crate::error::XmlError;
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

/// Наибольшая глубина вложенности элементов (ADR-0005 п. 4).
pub const MAX_DEPTH: usize = 256;
/// Наибольшее число атрибутов у элемента (без `xmlns`).
pub const MAX_ATTRIBUTES: usize = 128;
/// Наибольшая длина значения атрибута, байт.
pub const MAX_ATTR_LEN: usize = 64 * 1024;
/// Наибольшая длина текстового узла, байт.
pub const MAX_TEXT_LEN: usize = 4 * 1024 * 1024;
/// Наибольшая длина URI пространства имён, байт.
pub const MAX_NS_URI_LEN: usize = 256;
/// Наибольшее число одновременно действующих объявлений `xmlns` (по всей глубине).
pub const MAX_LIVE_BINDINGS: usize = 4096;

const XML_NS: &str = "http://www.w3.org/XML/1998/namespace";
const STRICT_PREFIX: &str = "http://purl.oclc.org/ooxml/";
const TRANSITIONAL_PREFIX: &str = "http://schemas.openxmlformats.org/";

/// Исключения из общего правила: у Transitional другое написание (дефис вместо camelCase).
const STRICT_EXCEPTIONS: &[(&str, &str)] = &[
    (
        "officeDocument/extendedProperties",
        "officeDocument/2006/extended-properties",
    ),
    (
        "officeDocument/customProperties",
        "officeDocument/2006/custom-properties",
    ),
    (
        "officeDocument/relationships/extendedProperties",
        "officeDocument/2006/relationships/extended-properties",
    ),
    (
        "officeDocument/relationships/customProperties",
        "officeDocument/2006/relationships/custom-properties",
    ),
];

/// Переводит URI Strict OOXML в Transitional; для прочих — без изменений.
///
/// `purl.oclc.org/ooxml/<область>/<остаток>` → `schemas.openxmlformats.org/<область>/2006/<остаток>`
/// (`wordprocessingml/main`, `drawingml/main`, `officeDocument/relationships[/тип]` и т.д.).
/// Возвращает признак, что URI был Strict.
#[must_use]
pub fn map_strict(uri: &str) -> (Cow<'_, str>, bool) {
    if let Some(rest) = uri.strip_prefix(STRICT_PREFIX) {
        for (strict, transitional) in STRICT_EXCEPTIONS {
            if rest == *strict {
                return (
                    Cow::Owned(format!("{TRANSITIONAL_PREFIX}{transitional}")),
                    true,
                );
            }
        }
    }
    if let Some(rest) = uri.strip_prefix(STRICT_PREFIX)
        && let Some((area, tail)) = rest.split_once('/')
        && !area.is_empty()
        && !tail.is_empty()
    {
        return (
            Cow::Owned(format!("{TRANSITIONAL_PREFIX}{area}/2006/{tail}")),
            true,
        );
    }
    (Cow::Borrowed(uri), false)
}

/// Декодирует часть в строку: UTF-8 или UTF-16 (по BOM; без BOM — по виду `<?`).
///
/// # Errors
/// `UnsupportedEncoding` — декларация `encoding` не UTF-8/UTF-16; `Malformed` — байты не
/// соответствуют кодировке.
pub fn decode_xml(bytes: &[u8]) -> Result<String, XmlError> {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8(rest.to_vec()).map_err(|_| XmlError::Malformed);
    }
    let utf16 = |data: &[u8], le: bool| -> Result<String, XmlError> {
        if !data.len().is_multiple_of(2) {
            return Err(XmlError::Malformed);
        }
        let units: Vec<u16> = data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[a, b]| {
                if le {
                    u16::from_le_bytes([a, b])
                } else {
                    u16::from_be_bytes([a, b])
                }
            })
            .collect();
        String::from_utf16(&units).map_err(|_| XmlError::Malformed)
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, true);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, false);
    }
    // Без BOM: `<?` в UTF-16 без метки.
    if bytes.starts_with(&[0x3C, 0x00, 0x3F, 0x00]) {
        return utf16(bytes, true);
    }
    if bytes.starts_with(&[0x00, 0x3C, 0x00, 0x3F]) {
        return utf16(bytes, false);
    }
    String::from_utf8(bytes.to_vec()).map_err(|_| XmlError::Malformed)
}

/// Допустимый символ XML 1.0 (`Char`).
fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r')
        || ('\u{20}'..='\u{D7FF}').contains(&c)
        || ('\u{E000}'..='\u{FFFD}').contains(&c)
        || ('\u{10000}'..='\u{10FFFF}').contains(&c)
}

/// Имя с пространством имён (URI уже переведён из Strict в Transitional).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct QName {
    /// URI пространства имён; пустая строка — без пространства.
    pub ns: Rc<str>,
    /// Локальное имя.
    pub local: String,
}

/// Атрибут.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attr {
    /// Имя.
    pub name: QName,
    /// Значение (сущности раскрыты, недопустимые символы удалены).
    pub value: String,
}

/// Элемент: имя и атрибуты (кроме объявлений `xmlns`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    /// Имя.
    pub name: QName,
    /// Атрибуты в порядке документа.
    pub attrs: Vec<Attr>,
}

impl Element {
    /// Значение атрибута по URI и локальному имени (`""` — атрибут без пространства).
    #[must_use]
    pub fn attr(&self, ns: &str, local: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| &*a.name.ns == ns && a.name.local == local)
            .map(|a| a.value.as_str())
    }

    /// Имя совпадает с `ns`/`local`.
    #[must_use]
    pub fn is(&self, ns: &str, local: &str) -> bool {
        &*self.name.ns == ns && self.name.local == local
    }
}

/// Событие чтения. `<a/>` даёт `Start` и сразу `End`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmlEvent {
    /// Начало элемента.
    Start(Element),
    /// Конец элемента.
    End,
    /// Текст (сущности раскрыты, CDATA включён, переводы строк нормализованы).
    Text(String),
}

/// Потоковый безопасный читатель XML.
pub struct XmlReader<'a> {
    reader: Reader<&'a [u8]>,
    /// Для каждого открытого элемента: префиксы, объявленные им (снимаются при закрытии).
    scopes: Vec<Vec<String>>,
    /// Действующие объявления: префикс → стек URI (после перевода Strict). Поиск O(1).
    bindings: HashMap<String, Vec<Rc<str>>>,
    /// Общие `Rc` для пустого URI и пространства `xml`.
    empty_ns: Rc<str>,
    xml_ns: Rc<str>,
    /// Всего действующих объявлений (ограничено `MAX_LIVE_BINDINGS`).
    live_bindings: usize,
    pending_end: bool,
    /// Событие, прочитанное сразу после накопленного текста.
    held: Option<XmlEvent>,
    text_buf: String,
    root_closed: bool,
    root_seen: bool,
    strict: bool,
    removed: u32,
    /// Проверять ли `mc:MustUnderstand` (выключено внутри непринятых веток `mc:AlternateContent`).
    check_mu: bool,
}

impl<'a> XmlReader<'a> {
    /// Читатель по декодированному тексту ([`decode_xml`]).
    #[must_use]
    pub fn new(text: &'a str) -> Self {
        let mut reader = Reader::from_str(text);
        let cfg = reader.config_mut();
        cfg.check_end_names = true;
        cfg.expand_empty_elements = false;
        cfg.trim_text(false);
        Self {
            reader,
            scopes: Vec::new(),
            bindings: HashMap::new(),
            live_bindings: 0,
            empty_ns: Rc::from(""),
            xml_ns: Rc::from(XML_NS),
            pending_end: false,
            held: None,
            text_buf: String::new(),
            root_closed: false,
            root_seen: false,
            strict: false,
            removed: 0,
            check_mu: true,
        }
    }

    /// Включает и выключает проверку `mc:MustUnderstand` (для пропускаемых веток).
    pub(crate) fn set_must_understand_check(&mut self, on: bool) {
        self.check_mu = on;
    }

    /// Встречалось ли пространство имён Strict OOXML.
    #[must_use]
    pub fn is_strict(&self) -> bool {
        self.strict
    }

    /// Сколько недопустимых символов удалено (предупреждение `invalidCharsRemoved`).
    #[must_use]
    pub fn invalid_chars_removed(&self) -> u32 {
        self.removed
    }

    /// Текущая глубина вложенности.
    ///
    /// Состояние (`depth`, `lookup_prefix`) соответствует *последнему прочитанному из потока
    /// событию*, а не последнему выданному: после `Text` читатель мог уже прочитать и придержать
    /// следующий `Start`/`End`, поэтому до выдачи этого события глубина и привязки префиксов уже
    /// сдвинуты. Для `lookup_prefix` вызывайте сразу после получения `Start`.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.scopes.len()
    }

    /// URI пространства имён, действующий для префикса в текущей позиции (для `mc:Ignorable`,
    /// где префиксы перечислены в значении атрибута). `""` — пространство по умолчанию.
    #[must_use]
    pub fn lookup_prefix(&self, prefix: &str) -> Option<&str> {
        if prefix == "xml" {
            return Some(XML_NS);
        }
        self.bindings
            .get(prefix)
            .and_then(|v| v.last())
            .map(|u| &**u)
    }

    /// Следующее событие; `Ok(None)` — конец документа (корневой элемент закрыт). Текст между
    /// элементами отдаётся одним событием (сущности и CDATA склеены), лимит — на весь узел.
    ///
    /// # Errors
    /// См. [`XmlError`].
    pub fn next_event(&mut self) -> Result<Option<XmlEvent>, XmlError> {
        if let Some(ev) = self.held.take() {
            return Ok(Some(ev));
        }
        loop {
            match self.raw_event()? {
                Some(XmlEvent::Text(t)) => {
                    if self.text_buf.len().saturating_add(t.len()) > MAX_TEXT_LEN {
                        return Err(XmlError::TextTooLong);
                    }
                    self.text_buf.push_str(&t);
                }
                other => {
                    if self.text_buf.is_empty() {
                        return Ok(other);
                    }
                    self.held = other;
                    return Ok(Some(XmlEvent::Text(std::mem::take(&mut self.text_buf))));
                }
            }
        }
    }

    fn raw_event(&mut self) -> Result<Option<XmlEvent>, XmlError> {
        if self.pending_end {
            self.pending_end = false;
            return Ok(Some(self.close()));
        }
        loop {
            let ev = self.reader.read_event().map_err(|_| XmlError::Malformed)?;
            match ev {
                Event::Start(e) => return self.open(&e, false).map(Some),
                Event::Empty(e) => return self.open(&e, true).map(Some),
                Event::End(_) => return Ok(Some(self.close())),
                Event::Text(t) => {
                    if self.scopes.is_empty() {
                        if !t.trim_matches([' ', '\t', '\r', '\n']).is_empty() {
                            return Err(XmlError::Malformed);
                        }
                        continue;
                    }
                    // Лимит — до копирования.
                    if t.len() > MAX_TEXT_LEN {
                        return Err(XmlError::TextTooLong);
                    }
                    return Ok(Some(self.text(&normalize_eol(&t))));
                }
                Event::CData(c) => {
                    if self.scopes.is_empty() {
                        return Err(XmlError::Malformed);
                    }
                    if c.len() > MAX_TEXT_LEN {
                        return Err(XmlError::TextTooLong);
                    }
                    return Ok(Some(self.text(&normalize_eol(&c))));
                }
                Event::GeneralRef(r) => {
                    if self.scopes.is_empty() {
                        return Err(XmlError::Malformed);
                    }
                    let mut buf = String::new();
                    let removed = push_reference(&mut buf, &r)?;
                    self.removed = self.removed.saturating_add(removed);
                    if buf.is_empty() {
                        continue;
                    }
                    return Ok(Some(XmlEvent::Text(buf)));
                }
                Event::DocType(_) => return Err(XmlError::Doctype),
                Event::Decl(d) => {
                    if let Some(enc) = d.encoding() {
                        let enc = enc.map_err(|_| XmlError::Malformed)?;
                        let e = enc.to_ascii_lowercase();
                        if !matches!(e.as_ref(), "utf-8" | "utf8" | "utf-16" | "utf16") {
                            return Err(XmlError::UnsupportedEncoding);
                        }
                    }
                }
                Event::Comment(_) | Event::PI(_) => {}
                Event::Eof => {
                    if !self.scopes.is_empty() || !self.root_seen {
                        return Err(XmlError::Malformed);
                    }
                    return Ok(None);
                }
            }
        }
    }

    fn text(&mut self, s: &str) -> XmlEvent {
        let (clean, n) = strip_invalid(s);
        self.removed = self.removed.saturating_add(n);
        XmlEvent::Text(clean)
    }

    fn close(&mut self) -> XmlEvent {
        if let Some(prefixes) = self.scopes.pop() {
            for p in prefixes {
                if let Some(stack) = self.bindings.get_mut(&p) {
                    stack.pop();
                    if stack.is_empty() {
                        self.bindings.remove(&p);
                    }
                }
                self.live_bindings = self.live_bindings.saturating_sub(1);
            }
        }
        if self.scopes.is_empty() {
            self.root_closed = true;
        }
        XmlEvent::End
    }

    fn resolve(&self, prefix: &str, is_attr: bool) -> Result<Rc<str>, XmlError> {
        if prefix == "xml" {
            return Ok(Rc::clone(&self.xml_ns));
        }
        if prefix.is_empty() && is_attr {
            return Ok(Rc::clone(&self.empty_ns));
        }
        match self.bindings.get(prefix).and_then(|v| v.last()) {
            Some(uri) => Ok(Rc::clone(uri)),
            None if prefix.is_empty() => Ok(Rc::clone(&self.empty_ns)),
            None => Err(XmlError::UnboundPrefix),
        }
    }

    fn open(&mut self, e: &BytesStart<'_>, empty: bool) -> Result<XmlEvent, XmlError> {
        if self.root_closed {
            return Err(XmlError::Malformed); // второй корневой элемент
        }
        if self.scopes.len() >= MAX_DEPTH {
            return Err(XmlError::TooDeep);
        }
        self.root_seen = true;
        let mut raw: Vec<(String, String)> = Vec::new();
        let mut declared: Vec<String> = Vec::new();
        // Объявления `xmlns` входят в тот же лимит, что и атрибуты.
        let mut count = 0usize;
        for a in e.attributes() {
            let a = a.map_err(|_| XmlError::Malformed)?;
            let key: &str = a.key.as_ref();
            if a.value.len() > MAX_ATTR_LEN {
                return Err(XmlError::AttributeTooLong);
            }
            count += 1;
            if count > MAX_ATTRIBUTES {
                return Err(XmlError::TooManyAttributes);
            }
            let (value, n) = unescape_attr(&a.value)?;
            self.removed = self.removed.saturating_add(n);
            if key == "xmlns" || key.starts_with("xmlns:") {
                let prefix = key.strip_prefix("xmlns:").unwrap_or("");
                if value.len() > MAX_NS_URI_LEN {
                    return Err(XmlError::AttributeTooLong);
                }
                // `xmlns:p=""` недопустимо (Namespaces in XML 1.0); `xml` и `xmlns` защищены.
                if (!prefix.is_empty() && value.is_empty())
                    || prefix == "xmlns"
                    || (prefix == "xml" && value != XML_NS)
                    || (prefix != "xml" && value == XML_NS)
                    || declared.iter().any(|p| p == prefix)
                {
                    return Err(XmlError::Malformed);
                }
                if self.live_bindings >= MAX_LIVE_BINDINGS {
                    return Err(XmlError::TooManyAttributes);
                }
                if prefix == "xml" {
                    continue;
                }
                let (uri, strict) = map_strict(&value);
                self.strict |= strict;
                self.bindings
                    .entry(prefix.to_string())
                    .or_default()
                    .push(Rc::from(uri.as_ref()));
                self.live_bindings += 1;
                declared.push(prefix.to_string());
            } else {
                raw.push((key.to_string(), value));
            }
        }
        let qn: String = e.name().as_ref().to_string();
        let name = self.split(&qn, false)?;
        let mut attrs: Vec<Attr> = Vec::with_capacity(raw.len());
        let mut seen: HashSet<QName> = HashSet::with_capacity(raw.len());
        for (k, v) in raw {
            let name = self.split(&k, true)?;
            // Разные префиксы одного URI — один и тот же атрибут.
            if !seen.insert(name.clone()) {
                return Err(XmlError::Malformed);
            }
            attrs.push(Attr { name, value: v });
        }
        // `mc:MustUnderstand` (ECMA-376 ч. 3, 10.1.4): непонятное пространство имён — отказ.
        if self.check_mu
            && let Some(list) = attrs
                .iter()
                .find(|a| &*a.name.ns == crate::mc::MC_NS && a.name.local == "MustUnderstand")
        {
            let ok = list.value.split_whitespace().all(|p| {
                self.lookup_prefix(p)
                    .is_some_and(|u| u == crate::mc::MC_NS || crate::mc::UNDERSTOOD_NS.contains(&u))
            });
            if !ok {
                return Err(XmlError::MustUnderstand);
            }
        }
        self.scopes.push(declared);
        self.pending_end = empty;
        Ok(XmlEvent::Start(Element { name, attrs }))
    }

    fn split(&self, qname: &str, is_attr: bool) -> Result<QName, XmlError> {
        let (prefix, local) = qname.split_once(':').unwrap_or(("", qname));
        if local.is_empty() {
            return Err(XmlError::Malformed);
        }
        Ok(QName {
            ns: self.resolve(prefix, is_attr)?,
            local: local.to_string(),
        })
    }
}

/// Нормализация переводов строк XML 1.0: `\r\n` и `\r` → `\n`.
fn normalize_eol(s: &str) -> String {
    if !s.contains('\r') {
        return s.to_string();
    }
    s.replace("\r\n", "\n").replace('\r', "\n")
}

fn strip_invalid(s: &str) -> (String, u32) {
    if s.chars().all(is_xml_char) {
        return (s.to_string(), 0);
    }
    let mut n = 0u32;
    let out: String = s
        .chars()
        .filter(|c| {
            let ok = is_xml_char(*c);
            if !ok {
                n = n.saturating_add(1);
            }
            ok
        })
        .collect();
    (out, n)
}

/// Раскрывает ссылку на сущность в `out`; возвращает число удалённых недопустимых символов.
fn push_reference(out: &mut String, name: &str) -> Result<u32, XmlError> {
    let r = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => {
            let num = name.strip_prefix('#').ok_or(XmlError::BadEntity)?;
            let code = if let Some(h) = num.strip_prefix('x') {
                if h.is_empty() || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(XmlError::BadEntity);
                }
                u32::from_str_radix(h, 16)
            } else {
                if num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(XmlError::BadEntity);
                }
                num.parse::<u32>()
            };
            // Слишком большое число — повреждение, а не «недопустимый символ».
            let code = code.map_err(|_| XmlError::BadEntity)?;
            match char::from_u32(code) {
                Some(c) if is_xml_char(c) => c,
                // &#0;, управляющие, одиночные суррогаты, U+FFFE/FFFF, > U+10FFFF.
                _ => return Ok(1),
            }
        }
    };
    out.push(r);
    Ok(0)
}

/// Раскрывает значение атрибута: сущности и недопустимые символы; `\t\n\r` → пробел.
fn unescape_attr(raw: &str) -> Result<(String, u32), XmlError> {
    let mut out = String::with_capacity(raw.len());
    let mut removed = 0u32;
    let mut rest = raw;
    while let Some(i) = rest.find('&') {
        let (head, tail) = rest.split_at(i);
        removed = removed.saturating_add(push_plain(&mut out, head));
        let tail = tail.get(1..).unwrap_or("");
        let j = tail.find(';').ok_or(XmlError::BadEntity)?;
        let (name, after) = tail.split_at(j);
        removed = removed.saturating_add(push_reference(&mut out, name)?);
        rest = after.get(1..).unwrap_or("");
    }
    removed = removed.saturating_add(push_plain(&mut out, rest));
    Ok((out, removed))
}

fn push_plain(out: &mut String, s: &str) -> u32 {
    let mut n = 0;
    for c in s.chars() {
        match c {
            '\t' | '\n' | '\r' => out.push(' '),
            c if is_xml_char(c) => out.push(c),
            _ => n += 1,
        }
    }
    n
}
