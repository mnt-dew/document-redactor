//! Поставляемые шрифты и подстановка (ADR-0002).
//!
//! Файлы шрифтов встраиваются в бинарник при сборке из `assets/fonts/` (единственный источник,
//! ADR-0002 п. 5). Системные шрифты не используются никогда: раскладка одинакова на любой ОС.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use rustybuzz::Face;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::LayoutError;

/// Встроенный файл шрифта.
struct EmbeddedFile {
    name: &'static str,
    data: &'static [u8],
}

macro_rules! embed {
    ($($name:literal),* $(,)?) => {
        &[$(EmbeddedFile {
            name: $name,
            data: include_bytes!(concat!("../../../assets/fonts/", $name)),
        }),*]
    };
}

/// Все поставляемые файлы шрифтов (ADR-0002, итог P-5). Порядок — по имени файла.
const FILES: &[EmbeddedFile] = embed!(
    "LiberationMono-Bold.ttf",
    "LiberationMono-BoldItalic.ttf",
    "LiberationMono-Italic.ttf",
    "LiberationMono-Regular.ttf",
    "LiberationSans-Bold.ttf",
    "LiberationSans-BoldItalic.ttf",
    "LiberationSans-Italic.ttf",
    "LiberationSans-Regular.ttf",
    "PTAstraSerif-Bold.ttf",
    "PTAstraSerif-BoldItalic.ttf",
    "PTAstraSerif-Italic.ttf",
    "PTAstraSerif-Regular.ttf",
);

/// Таблица подстановки (ADR-0002 п. 3).
const SUBSTITUTIONS_JSON: &str = include_str!("../../../assets/fonts/substitutions.json");

/// Класс гарнитуры для подстановки неизвестных шрифтов.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FontClass {
    Serif,
    Sans,
    Mono,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StyleFiles {
    regular: String,
    bold: String,
    italic: String,
    bold_italic: String,
}

#[derive(Debug, Deserialize)]
struct FamilySpec {
    name: String,
    files: StyleFiles,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SubstitutionsSpec {
    version: u32,
    families: Vec<FamilySpec>,
    metric_compatible: BTreeMap<String, String>,
    class_hints: BTreeMap<String, FontClass>,
    fallback_by_class: BTreeMap<FontClass, String>,
    default_class: FontClass,
}

/// Индекс начертания конкретной гарнитуры в [`FontSet`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FaceId(pub(crate) u16);

/// Как найден шрифт раскладки для имени из документа.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Substitution {
    /// Имя совпадает с поставляемой гарнитурой.
    Exact,
    /// Метрически совместимая замена (ширины совпадают, предупреждение не нужно).
    MetricCompatible,
    /// Замена шрифтом того же класса: строки могут отличаться от оригинала,
    /// пользователю показывается предупреждение «шрифт заменён» (ADR-0002 п. 3).
    Fallback,
}

/// Результат подстановки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedFont {
    pub face: FaceId,
    pub substitution: Substitution,
}

struct Family {
    name: String,
    /// Начертания: обычный, жирный, курсив, жирный курсив.
    faces: [FaceId; 4],
}

/// Метрики начертания, нужные раскладке (в единицах шрифта).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FaceMetrics {
    pub units_per_em: u16,
    /// `hhea.ascender`.
    pub ascender: i16,
    /// `-hhea.descender` (положительное число).
    pub descender: i16,
    /// `hhea.lineGap`.
    pub line_gap: i16,
}

/// Загруженное начертание.
pub(crate) struct LoadedFace {
    pub(crate) file: &'static str,
    pub(crate) data: &'static [u8],
    pub(crate) face: Face<'static>,
    pub(crate) metrics: FaceMetrics,
}

/// Набор поставляемых шрифтов с таблицей подстановки.
pub struct FontSet {
    faces: Vec<LoadedFace>,
    families: Vec<Family>,
    metric_compatible: BTreeMap<String, usize>,
    class_hints: BTreeMap<String, FontClass>,
    fallback_by_class: BTreeMap<FontClass, usize>,
    default_class: FontClass,
    hash: String,
}

/// Ключ поиска гарнитуры: без учёта регистра и крайних пробелов.
fn key(name: &str) -> String {
    name.trim().to_lowercase()
}

impl FontSet {
    fn load() -> Result<Self, LayoutError> {
        let spec: SubstitutionsSpec = serde_json::from_str(SUBSTITUTIONS_JSON)
            .map_err(|e| LayoutError::Font(format!("substitutions.json: {e}")))?;
        if spec.version != 1 {
            return Err(LayoutError::Font(format!(
                "substitutions.json: неподдерживаемая версия {}",
                spec.version
            )));
        }

        let mut faces = Vec::with_capacity(FILES.len());
        for f in FILES {
            let face = Face::from_slice(f.data, 0)
                .ok_or_else(|| LayoutError::Font(format!("{}: не удалось разобрать", f.name)))?;
            let hhea = face.tables().hhea;
            let metrics = FaceMetrics {
                units_per_em: AsRef::<rustybuzz::ttf_parser::Face<'_>>::as_ref(&face)
                    .units_per_em(),
                ascender: hhea.ascender,
                descender: hhea.descender.saturating_neg(),
                line_gap: hhea.line_gap,
            };
            if metrics.units_per_em == 0 {
                return Err(LayoutError::Font(format!("{}: unitsPerEm = 0", f.name)));
            }
            faces.push(LoadedFace {
                file: f.name,
                data: f.data,
                face,
                metrics,
            });
        }
        let face_by_file = |file: &str| -> Result<FaceId, LayoutError> {
            FILES
                .iter()
                .position(|f| f.name == file)
                .and_then(|i| u16::try_from(i).ok())
                .map(FaceId)
                .ok_or_else(|| LayoutError::Font(format!("substitutions.json: нет файла {file}")))
        };

        let mut families = Vec::new();
        for fam in &spec.families {
            families.push(Family {
                name: fam.name.clone(),
                faces: [
                    face_by_file(&fam.files.regular)?,
                    face_by_file(&fam.files.bold)?,
                    face_by_file(&fam.files.italic)?,
                    face_by_file(&fam.files.bold_italic)?,
                ],
            });
        }
        let family_index = |name: &str| -> Result<usize, LayoutError> {
            families
                .iter()
                .position(|f| key(&f.name) == key(name))
                .ok_or_else(|| {
                    LayoutError::Font(format!("substitutions.json: нет гарнитуры {name}"))
                })
        };
        let mut metric_compatible = BTreeMap::new();
        for (from, to) in &spec.metric_compatible {
            metric_compatible.insert(key(from), family_index(to)?);
        }
        let mut fallback_by_class = BTreeMap::new();
        for (class, to) in &spec.fallback_by_class {
            fallback_by_class.insert(*class, family_index(to)?);
        }
        if !fallback_by_class.contains_key(&spec.default_class) {
            return Err(LayoutError::Font(
                "substitutions.json: нет замены для класса по умолчанию".to_owned(),
            ));
        }
        let class_hints = spec.class_hints.iter().map(|(k, v)| (key(k), *v)).collect();

        Ok(Self {
            faces,
            families,
            metric_compatible,
            class_hints,
            fallback_by_class,
            default_class: spec.default_class,
            hash: compute_hash(),
        })
    }

    /// SHA-256 набора шрифтов и таблицы подстановки (`fontSetHash`, ADR-0002 п. 5).
    pub fn hash(&self) -> &str {
        &self.hash
    }

    /// Имена поставляемых гарнитур.
    pub fn family_names(&self) -> impl Iterator<Item = &str> {
        self.families.iter().map(|f| f.name.as_str())
    }

    /// Класс гарнитуры для неизвестного имени: подсказка из таблицы, затем по словам в имени.
    fn class_of(&self, name: &str) -> FontClass {
        let k = key(name);
        if let Some(c) = self.class_hints.get(&k) {
            return *c;
        }
        const MONO: [&str; 4] = ["mono", "courier", "consol", "typewriter"];
        const SANS: [&str; 7] = [
            "sans", "arial", "helvet", "verdana", "tahoma", "calibri", "segoe",
        ];
        if MONO.iter().any(|w| k.contains(w)) {
            FontClass::Mono
        } else if SANS.iter().any(|w| k.contains(w)) {
            FontClass::Sans
        } else if k.contains("serif") || k.contains("times") {
            FontClass::Serif
        } else {
            self.default_class
        }
    }

    /// Подбирает шрифт раскладки для имени из документа (ADR-0002 п. 3). Имя в документе
    /// не меняется (п. 4) — подстановка действует только при раскладке.
    pub fn resolve(&self, family: &str, bold: bool, italic: bool) -> ResolvedFont {
        let style = usize::from(bold) + 2 * usize::from(italic);
        let k = key(family);
        let (index, substitution) =
            if let Some(i) = self.families.iter().position(|f| key(&f.name) == k) {
                (i, Substitution::Exact)
            } else if let Some(&i) = self.metric_compatible.get(&k) {
                (i, Substitution::MetricCompatible)
            } else {
                let class = self.class_of(family);
                let i = self
                    .fallback_by_class
                    .get(&class)
                    .or_else(|| self.fallback_by_class.get(&self.default_class))
                    .copied()
                    .unwrap_or(0);
                (i, Substitution::Fallback)
            };
        let face = self
            .families
            .get(index)
            .and_then(|f| f.faces.get(style))
            .copied()
            .unwrap_or(FaceId(0));
        ResolvedFont { face, substitution }
    }

    pub(crate) fn face(&self, id: FaceId) -> Option<&LoadedFace> {
        self.faces.get(usize::from(id.0))
    }

    /// Метрики начертания.
    pub fn metrics(&self, id: FaceId) -> Option<FaceMetrics> {
        self.face(id).map(|f| f.metrics)
    }

    /// Имя файла начертания (для отчётов и тестов).
    pub fn file_name(&self, id: FaceId) -> Option<&'static str> {
        self.face(id).map(|f| f.file)
    }

    /// Содержимое файла шрифта (TrueType) — для встраивания подмножества в PDF (S0-24,
    /// IO-8): PDF рисует текст тем же файлом, которым его измерила раскладка.
    pub fn face_data(&self, id: FaceId) -> Option<&'static [u8]> {
        self.face(id).map(|f| f.data)
    }

    /// Имя поставляемой гарнитуры, к которой относится начертание (например,
    /// «PT Astra Serif»). Нужно интерфейсу, чтобы рисовать текст тем же файлом шрифта,
    /// которым его измерила раскладка (S0-22).
    pub fn family_name(&self, id: FaceId) -> Option<&str> {
        self.families
            .iter()
            .find(|f| f.faces.contains(&id))
            .map(|f| f.name.as_str())
    }

    /// Начертание (жирный, курсив) по месту в гарнитуре: обычный, жирный, курсив, жирный
    /// курсив. Нужно интерфейсу, чтобы выбрать тот же файл шрифта через `@font-face`.
    pub fn face_style(&self, id: FaceId) -> Option<(bool, bool)> {
        self.families.iter().find_map(|f| {
            f.faces
                .iter()
                .position(|&x| x == id)
                .map(|i| (i & 1 == 1, i & 2 == 2))
        })
    }

    /// Ширина символа по таблице `hmtx` (без shaping), в единицах шрифта.
    pub fn char_advance(&self, id: FaceId, c: char) -> Option<u16> {
        let face = &self.face(id)?.face;
        let gid = face.glyph_index(c)?;
        face.glyph_hor_advance(gid)
    }
}

/// SHA-256 по всем файлам (имя, длина, содержимое — в порядке имён) и `substitutions.json`.
fn compute_hash() -> String {
    let mut h = Sha256::new();
    h.update(b"rdk-layout-fontset-v1\0");
    for f in FILES {
        h.update(f.name.as_bytes());
        h.update([0u8]);
        h.update((f.data.len() as u64).to_le_bytes());
        h.update(f.data);
    }
    h.update(b"substitutions.json\0");
    h.update(SUBSTITUTIONS_JSON.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

static FONT_SET: OnceLock<Result<FontSet, LayoutError>> = OnceLock::new();

/// Общий набор шрифтов (загружается один раз за процесс).
pub fn font_set() -> Result<&'static FontSet, LayoutError> {
    FONT_SET
        .get_or_init(FontSet::load)
        .as_ref()
        .map_err(Clone::clone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_bundled_fonts() {
        let fs = font_set().unwrap();
        let names: Vec<_> = fs.family_names().collect();
        assert_eq!(
            names,
            ["PT Astra Serif", "Liberation Sans", "Liberation Mono"]
        );
        assert_eq!(fs.hash().len(), 64);
    }

    #[test]
    fn resolves_substitutions() {
        let fs = font_set().unwrap();
        let file = |n: &str, b: bool, i: bool| {
            let r = fs.resolve(n, b, i);
            (fs.file_name(r.face).unwrap(), r.substitution)
        };
        use Substitution::*;
        assert_eq!(
            file("Times New Roman", false, false),
            ("PTAstraSerif-Regular.ttf", MetricCompatible)
        );
        assert_eq!(
            file("  times new roman ", true, true),
            ("PTAstraSerif-BoldItalic.ttf", MetricCompatible)
        );
        assert_eq!(
            file("Arial", true, false),
            ("LiberationSans-Bold.ttf", MetricCompatible)
        );
        assert_eq!(
            file("Courier New", false, true),
            ("LiberationMono-Italic.ttf", MetricCompatible)
        );
        assert_eq!(
            file("PT Astra Serif", false, false),
            ("PTAstraSerif-Regular.ttf", Exact)
        );
        assert_eq!(
            file("Calibri", false, false),
            ("LiberationSans-Regular.ttf", Fallback)
        );
        assert_eq!(
            file("Consolas", false, false),
            ("LiberationMono-Regular.ttf", Fallback)
        );
        assert_eq!(
            file("Some Sans", false, false),
            ("LiberationSans-Regular.ttf", Fallback)
        );
        assert_eq!(
            file("Неизвестный", false, false),
            ("PTAstraSerif-Regular.ttf", Fallback)
        );
    }

    #[test]
    fn metrics_are_times_compatible() {
        // ADR-0002, итог P-5: UPM 2048, hhea 1825/443/87 (как у Times New Roman).
        let fs = font_set().unwrap();
        let r = fs.resolve("Times New Roman", false, false);
        let m = fs.metrics(r.face).unwrap();
        assert_eq!(m.units_per_em, 2048);
        assert_eq!((m.ascender, m.descender, m.line_gap), (1825, 443, 87));
    }

    #[test]
    fn family_name_of_resolved_face() {
        let fs = font_set().unwrap();
        let cases = [
            ("Times New Roman", true, true, "PT Astra Serif"),
            ("Arial", false, true, "Liberation Sans"),
            ("Courier New", true, false, "Liberation Mono"),
            ("Неизвестный шрифт", false, false, "PT Astra Serif"),
        ];
        for (family, bold, italic, expected) in cases {
            let r = fs.resolve(family, bold, italic);
            assert_eq!(fs.family_name(r.face), Some(expected), "{family}");
            assert_eq!(fs.face_style(r.face), Some((bold, italic)), "{family}");
        }
    }
}
