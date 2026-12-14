//! Пакет OPC (ECMA-376 ч. 2): типы содержимого, связи, основная часть (IO-1, ADR-0005, ADR-0008).
//!
//! - ZIP читается только через `rdk_model::container::SafeZip` (лимиты ADR-0005), XML — только
//!   через `read_structured` и [`crate::xml::XmlReader`];
//! - основная часть находится по связи `officeDocument` из `_rels/.rels`, а не по имени файла;
//! - имена частей сравниваются без учёта регистра и формы Unicode (NFC); цели связей
//!   раскрываются из percent-кодирования и нормализуются (`.`, `..`);
//! - Strict OOXML: URI пространств имён и типы связей приводятся к Transitional;
//! - `TargetMode="External"` не загружается никогда (SHELL-2/3, ADR-0008 п. 4);
//! - `.docm` и OLE-контейнер (зашифрованный документ, `.doc`) — `unsupported_format`.

use crate::error::{DocxError, OpcProblem, UnsupportedFormat};
use crate::xml::{Element, XmlEvent, XmlReader, decode_xml, map_strict};
use rdk_model::container::{Limits, SafeZip};
use std::collections::{HashMap, HashSet};
use unicode_normalization::UnicodeNormalization;

const CT_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const RELS_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
/// Тип связи основной части (Transitional; Strict приводится к нему).
pub const REL_OFFICE_DOCUMENT: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
/// Тип содержимого основной части документа Word.
pub const CT_WORD_MAIN: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
/// Тип содержимого основной части шаблона Word (`.dotx`).
pub const CT_WORD_TEMPLATE_MAIN: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml";

/// Сигнатура OLE/CFB (зашифрованный OOXML, `.doc`).
const OLE_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

const CONTENT_TYPES: &str = "[Content_Types].xml";
const ROOT_RELS: &str = "_rels/.rels";

/// Ключ уже раскрытого имени: NFC, нижний регистр, без ведущего `/`.
fn key_decoded(name: &str) -> String {
    name.trim_start_matches('/')
        .nfc()
        .collect::<String>()
        .to_lowercase()
}

/// Ключ имени части: percent-кодирование раскрывается (`%64` = `d`; закрывает ограничение (2)
/// ADR-0005 для имён записей, `Override` и целей связей); недопустимое кодирование — имя как есть.
fn key(name: &str) -> String {
    match percent_decode(name) {
        Some(d) => key_decoded(&d),
        None => key_decoded(name),
    }
}

/// Цель связи.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// Часть пакета: имя как в архиве, без ведущего `/` (если часть есть) либо нормализованный путь.
    Internal(String),
    /// Внешний ресурс (`TargetMode="External"`): не загружается, строка — как в файле.
    External(String),
}

/// Связь (`w:Relationship`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relationship {
    /// Идентификатор (`r:id`).
    pub id: String,
    /// Тип (Strict приведён к Transitional).
    pub rel_type: String,
    /// Цель.
    pub target: Target,
}

#[derive(Default)]
struct ContentTypes {
    defaults: HashMap<String, String>,
    overrides: HashMap<String, String>,
}

/// Предупреждение при чтении пакета (в `ImportWarning` превращается на уровне импорта).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpcWarning {
    /// Код (`relationshipSkipped`: некорректная связь, не относящаяся к основной части).
    pub code: &'static str,
    /// Часть со связями.
    pub part: String,
}

/// Открытый пакет DOCX.
pub struct Package<'a> {
    zip: SafeZip<'a>,
    /// ключ → имя записи в архиве.
    index: HashMap<String, String>,
    types: ContentTypes,
    main: String,
    strict: bool,
    removed: u32,
    warnings: Vec<OpcWarning>,
}

impl<'a> Package<'a> {
    /// Открывает пакет: проверяет формат, читает `[Content_Types].xml` и `_rels/.rels`,
    /// определяет основную часть.
    ///
    /// # Errors
    /// `unsupported_format` — OLE-контейнер, `.docm`, не документ Word; `corrupted` /
    /// `limits_exceeded` — по ADR-0005.
    pub fn open(bytes: &'a [u8], limits: &Limits) -> Result<Self, DocxError> {
        if bytes.starts_with(&OLE_MAGIC) {
            return Err(DocxError::Unsupported(UnsupportedFormat::OleContainer));
        }
        let zip = SafeZip::open(bytes, limits)?;
        let mut index = HashMap::new();
        for e in zip.entries() {
            if e.is_dir {
                continue;
            }
            if index.insert(key(&e.name), e.name.clone()).is_some() {
                return Err(DocxError::opc(OpcProblem::DuplicatePart, &e.name));
            }
        }
        let mut pkg = Self {
            zip,
            index,
            types: ContentTypes::default(),
            main: String::new(),
            strict: false,
            removed: 0,
            warnings: Vec::new(),
        };
        pkg.types = pkg.read_content_types()?;
        let rels = pkg.read_relationships_file(ROOT_RELS, "")?;
        let mut mains = rels.iter().filter(|r| r.rel_type == REL_OFFICE_DOCUMENT);
        let main = mains
            .next()
            .ok_or_else(|| DocxError::opc(OpcProblem::NoMainDocument, ROOT_RELS))?;
        if mains.next().is_some() {
            return Err(DocxError::opc(OpcProblem::AmbiguousMainDocument, ROOT_RELS));
        }
        let Target::Internal(main_name) = &main.target else {
            return Err(DocxError::opc(OpcProblem::NoMainDocument, ROOT_RELS));
        };
        if !pkg.has_part(main_name) {
            return Err(DocxError::opc(OpcProblem::MissingPart, main_name));
        }
        pkg.main = main_name.clone();
        let ct = pkg
            .content_type(main_name)
            .ok_or_else(|| DocxError::opc(OpcProblem::NoContentType, main_name))?;
        // Документ и шаблон (`.dotx`) принимаются; макросы (`.docm`, `.dotm`) — нет (ADR-0008).
        let ct_l = ct.to_ascii_lowercase();
        if ct_l != CT_WORD_MAIN && ct_l != CT_WORD_TEMPLATE_MAIN {
            let kind = if ct_l.contains("macroenabled") {
                UnsupportedFormat::MacroEnabled
            } else {
                UnsupportedFormat::NotWordDocument
            };
            return Err(DocxError::Unsupported(kind));
        }
        Ok(pkg)
    }

    /// Имя основной части (как в архиве, без ведущего `/`).
    #[must_use]
    pub fn main_part(&self) -> &str {
        &self.main
    }

    /// Strict OOXML (по типам связей пакета; части Strict при разборе XML — `XmlReader::is_strict`).
    #[must_use]
    pub fn is_strict(&self) -> bool {
        self.strict
    }

    /// Сколько недопустимых символов удалено при чтении служебных частей пакета.
    #[must_use]
    pub fn invalid_chars_removed(&self) -> u32 {
        self.removed
    }

    /// Предупреждения чтения пакета.
    #[must_use]
    pub fn warnings(&self) -> &[OpcWarning] {
        &self.warnings
    }

    /// Есть ли часть (без учёта регистра и формы Unicode).
    #[must_use]
    pub fn has_part(&self, name: &str) -> bool {
        self.index.contains_key(&key(name))
    }

    /// Тип содержимого части: `Override`, иначе `Default` по расширению.
    #[must_use]
    pub fn content_type(&self, name: &str) -> Option<&str> {
        let k = key(name);
        if let Some(t) = self.types.overrides.get(&k) {
            return Some(t.as_str());
        }
        let file = k.rsplit('/').next().unwrap_or("");
        let ext = file.rsplit_once('.')?.1;
        self.types.defaults.get(ext).map(String::as_str)
    }

    /// Связи части (`""` или `"/"` — пакета). Нет файла связей — пустой список.
    ///
    /// # Errors
    /// Повреждённый XML или структура связей.
    pub fn relationships(&mut self, part: &str) -> Result<Vec<Relationship>, DocxError> {
        let part = part.trim_start_matches('/');
        let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
        let rels_name = if part.is_empty() {
            ROOT_RELS.to_string()
        } else if dir.is_empty() {
            format!("_rels/{file}.rels")
        } else {
            format!("{dir}/_rels/{file}.rels")
        };
        if !self.has_part(&rels_name) {
            return Ok(Vec::new());
        }
        self.read_relationships_file(&rels_name, dir)
    }

    /// Внутренние связи части заданного типа (Transitional-URI).
    ///
    /// # Errors
    /// Как у [`Package::relationships`].
    pub fn related(&mut self, part: &str, rel_type: &str) -> Result<Vec<Relationship>, DocxError> {
        Ok(self
            .relationships(part)?
            .into_iter()
            .filter(|r| r.rel_type == rel_type && matches!(r.target, Target::Internal(_)))
            .collect())
    }

    /// Читает XML-часть (через `read_structured`, в бюджет XML) и декодирует в строку.
    ///
    /// # Errors
    /// Контейнер, кодировка.
    pub fn read_xml_part(&mut self, name: &str) -> Result<String, DocxError> {
        let actual = self.actual(name)?;
        let bytes = self.zip.read_structured(&actual)?;
        decode_xml(&bytes).map_err(|e| DocxError::xml(e, &actual))
    }

    /// Заявленный в архиве распакованный размер части, байт (недоверенный: проверка до чтения).
    #[must_use]
    pub fn part_size(&self, name: &str) -> Option<u64> {
        let actual = self.actual(name).ok()?;
        self.zip
            .entries()
            .find(|e| e.name == actual)
            .map(|e| e.declared_size)
    }

    /// Читает двоичную часть (изображение и т.п.) — не в бюджет XML.
    ///
    /// # Errors
    /// Контейнер.
    pub fn read_binary_part(&mut self, name: &str) -> Result<Vec<u8>, DocxError> {
        let actual = self.actual(name)?;
        Ok(self.zip.read(&actual)?)
    }

    fn actual(&self, name: &str) -> Result<String, DocxError> {
        self.index
            .get(&key(name))
            .cloned()
            .ok_or_else(|| DocxError::opc(OpcProblem::MissingPart, name))
    }

    fn read_content_types(&mut self) -> Result<ContentTypes, DocxError> {
        let text = self.read_xml_part(CONTENT_TYPES)?;
        let mut rd = XmlReader::new(&text);
        let mut ct = ContentTypes::default();
        let mut depth = 0usize;
        let bad = || DocxError::opc(OpcProblem::BadStructure, CONTENT_TYPES);
        while let Some(ev) = rd
            .next_event()
            .map_err(|e| DocxError::xml(e, CONTENT_TYPES))?
        {
            match ev {
                XmlEvent::Start(el) => {
                    depth += 1;
                    match (depth, el.name.local.as_str()) {
                        (1, "Types") if &*el.name.ns == CT_NS => {}
                        (2, "Default") if &*el.name.ns == CT_NS => {
                            let ext = el.attr("", "Extension").ok_or_else(bad)?;
                            let t = el.attr("", "ContentType").ok_or_else(bad)?;
                            if ct
                                .defaults
                                .insert(ext.to_lowercase(), t.to_string())
                                .is_some()
                            {
                                return Err(bad());
                            }
                        }
                        (2, "Override") if &*el.name.ns == CT_NS => {
                            let p = el.attr("", "PartName").ok_or_else(bad)?;
                            let t = el.attr("", "ContentType").ok_or_else(bad)?;
                            if !p.starts_with('/') {
                                return Err(DocxError::opc(OpcProblem::BadPartName, CONTENT_TYPES));
                            }
                            if ct.overrides.insert(key(p), t.to_string()).is_some() {
                                return Err(bad());
                            }
                        }
                        _ => return Err(bad()),
                    }
                }
                XmlEvent::End => depth -= 1,
                XmlEvent::Text(t) => {
                    if !t.trim().is_empty() {
                        return Err(bad());
                    }
                }
            }
        }
        self.removed = self.removed.saturating_add(rd.invalid_chars_removed());
        Ok(ct)
    }

    fn read_relationships_file(
        &mut self,
        name: &str,
        base_dir: &str,
    ) -> Result<Vec<Relationship>, DocxError> {
        let actual = self.actual(name)?;
        let text = self.read_xml_part(&actual)?;
        let mut rd = XmlReader::new(&text);
        let mut out: Vec<Relationship> = Vec::new();
        let mut ids: HashSet<String> = HashSet::new();
        let mut depth = 0usize;
        let bad = || DocxError::opc(OpcProblem::BadStructure, &actual);
        while let Some(ev) = rd.next_event().map_err(|e| DocxError::xml(e, &actual))? {
            match ev {
                XmlEvent::Start(el) => {
                    depth += 1;
                    match (depth, el.name.local.as_str()) {
                        (1, "Relationships") if &*el.name.ns == RELS_NS => {}
                        (2, "Relationship") if &*el.name.ns == RELS_NS => {
                            let Some(rel) = self.relationship(&el, base_dir, &actual)? else {
                                continue;
                            };
                            if !ids.insert(rel.id.clone()) {
                                return Err(DocxError::opc(
                                    OpcProblem::DuplicateRelationshipId,
                                    &actual,
                                ));
                            }
                            out.push(rel);
                        }
                        _ => return Err(bad()),
                    }
                }
                XmlEvent::End => depth -= 1,
                XmlEvent::Text(t) => {
                    if !t.trim().is_empty() {
                        return Err(bad());
                    }
                }
            }
        }
        self.removed = self.removed.saturating_add(rd.invalid_chars_removed());
        Ok(out)
    }

    /// Разбирает одну связь. Строго — только `officeDocument` (без неё документа нет);
    /// прочие некорректные связи пропускаются с предупреждением (ADR-0008).
    fn relationship(
        &mut self,
        el: &Element,
        base_dir: &str,
        part: &str,
    ) -> Result<Option<Relationship>, DocxError> {
        let ty = el.attr("", "Type").map(map_strict);
        let is_main = ty.as_ref().is_some_and(|(t, _)| t == REL_OFFICE_DOCUMENT);
        let parsed = self.relationship_strict(el, base_dir, part);
        match parsed {
            Ok(rel) => Ok(Some(rel)),
            Err(e) if is_main => Err(e),
            Err(_) => {
                self.warnings.push(OpcWarning {
                    code: "relationshipSkipped",
                    part: part.to_string(),
                });
                Ok(None)
            }
        }
    }

    fn relationship_strict(
        &mut self,
        el: &Element,
        base_dir: &str,
        part: &str,
    ) -> Result<Relationship, DocxError> {
        let bad = || DocxError::opc(OpcProblem::BadStructure, part);
        let id = el.attr("", "Id").ok_or_else(bad)?.to_string();
        let ty = el.attr("", "Type").ok_or_else(bad)?;
        let target = el.attr("", "Target").ok_or_else(bad)?;
        let (ty, strict) = map_strict(ty);
        let external = match el.attr("", "TargetMode") {
            None | Some("Internal") => false,
            Some("External") => true,
            Some(_) => return Err(bad()),
        };
        let target = if external {
            Target::External(target.to_string())
        } else {
            let resolved = resolve_target(base_dir, target)
                .ok_or_else(|| DocxError::opc(OpcProblem::BadPartName, part))?;
            // Цель — имя как в архиве; нет такой части — связь пропускается (для officeDocument — отказ).
            let name = self
                .index
                .get(&key_decoded(&resolved))
                .cloned()
                .ok_or_else(|| DocxError::opc(OpcProblem::MissingPart, part))?;
            Target::Internal(name)
        };
        self.strict |= strict;
        Ok(Relationship {
            id,
            rel_type: ty.into_owned(),
            target,
        })
    }
}

/// Разрешает цель связи относительно каталога источника: percent-декодирование, `.`/`..`,
/// запрет `\`, пустых сегментов и выхода выше корня. Результат — без ведущего `/`.
fn resolve_target(base_dir: &str, target: &str) -> Option<String> {
    let target = target.split('#').next().unwrap_or("");
    if target.is_empty() || target.contains('\\') {
        return None;
    }
    let decoded = percent_decode(target)?;
    if decoded.contains('\\') || decoded.chars().any(char::is_control) {
        return None;
    }
    let joined = if let Some(abs) = decoded.strip_prefix('/') {
        abs.to_string()
    } else if base_dir.is_empty() {
        decoded
    } else {
        format!("{base_dir}/{decoded}")
    };
    let mut stack: Vec<&str> = Vec::new();
    for seg in joined.split('/') {
        match seg {
            "" => return None,
            "." => {}
            ".." => {
                stack.pop()?;
            }
            s => stack.push(s),
        }
    }
    if stack.is_empty() {
        return None;
    }
    Some(stack.join("/"))
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = *b.get(i)?;
        if c == b'%' {
            let h = b.get(i + 1..i + 3)?;
            if !h.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            out.push(u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(c);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::percent_decode;

    #[test]
    fn percent_decode_strict_hex() {
        // `%+A` — не шестнадцатеричная пара: не раскрывается, цель отвергается.
        assert_eq!(percent_decode("%+A"), None);
        assert_eq!(percent_decode("%A"), None);
        assert_eq!(percent_decode("%zz"), None);
        assert_eq!(percent_decode("a%20b").as_deref(), Some("a b"));
    }
}
