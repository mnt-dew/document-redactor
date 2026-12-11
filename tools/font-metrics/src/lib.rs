//! Прототип P-5 (RISK-5, ADR-0002): сравнение ширин символов (advance width) шрифтов-кандидатов
//! с метрически эталонными шрифтами Microsoft (Times New Roman, Arial, Courier New).
//!
//! Утилита разработчика, в поставку не входит (план этапа 0, раздел 2, `tools/`).
//! Файлы шрифтов Microsoft в репозиторий не кладутся: из них извлекаются только таблицы
//! ширин рабочего набора и SHA-256 исходных файлов (ADR-0002, п. 2).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Ошибки утилиты.
#[derive(Debug, thiserror::Error)]
pub enum MetricsError {
    #[error("не удалось прочитать файл {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("файл {path} не является шрифтом TrueType/OpenType: {reason}")]
    Parse { path: String, reason: String },
    #[error("ошибка JSON в {path}: {source}")]
    Json {
        path: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("{0}")]
    Usage(String),
}

/// Начертание.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Style {
    Regular,
    Bold,
    Italic,
    BoldItalic,
}

impl Style {
    /// Все четыре начертания (ADR-0002, п. 2).
    pub const ALL: [Style; 4] = [
        Style::Regular,
        Style::Bold,
        Style::Italic,
        Style::BoldItalic,
    ];

    /// Название по-русски для отчёта.
    pub fn title_ru(self) -> &'static str {
        match self {
            Style::Regular => "обычный",
            Style::Bold => "жирный",
            Style::Italic => "курсив",
            Style::BoldItalic => "жирный курсив",
        }
    }

    /// Суффикс в именах файлов поставляемых шрифтов (`PTAstraSerif-Bold.ttf`).
    pub fn file_suffix(self) -> &'static str {
        match self {
            Style::Regular => "Regular",
            Style::Bold => "Bold",
            Style::Italic => "Italic",
            Style::BoldItalic => "BoldItalic",
        }
    }
}

/// Пара «эталонный шрифт Microsoft → кандидат на замену».
#[derive(Debug, Clone, Copy)]
pub struct Pairing {
    /// Имя эталона (как в документе).
    pub reference: &'static str,
    /// Префикс имени файла эталона в `C:\Windows\Fonts` и суффиксы начертаний.
    pub reference_files: [&'static str; 4],
    /// Префикс имени файла кандидата (`PTAstraSerif` → `PTAstraSerif-Regular.ttf`).
    pub candidate: &'static str,
}

/// Пары для сравнения (ADR-0002, п. 3; план этапа 0, S0-34).
pub const PAIRINGS: [Pairing; 4] = [
    Pairing {
        reference: "Times New Roman",
        reference_files: ["times.ttf", "timesbd.ttf", "timesi.ttf", "timesbi.ttf"],
        candidate: "PTAstraSerif",
    },
    Pairing {
        reference: "Times New Roman",
        reference_files: ["times.ttf", "timesbd.ttf", "timesi.ttf", "timesbi.ttf"],
        candidate: "LiberationSerif",
    },
    Pairing {
        reference: "Arial",
        reference_files: ["arial.ttf", "arialbd.ttf", "ariali.ttf", "arialbi.ttf"],
        candidate: "LiberationSans",
    },
    Pairing {
        reference: "Courier New",
        reference_files: ["cour.ttf", "courbd.ttf", "couri.ttf", "courbi.ttf"],
        candidate: "LiberationMono",
    },
];

/// Рабочий набор символов (ADR-0002, п. 2): латиница, цифры и ASCII-знаки, кириллица А–я, Ёё,
/// «» „“ ” ‘ ’ – — … № § неразрывный пробел, мягкий перенос.
pub fn working_set() -> Vec<char> {
    let mut set: Vec<char> = (0x20u8..=0x7E).map(char::from).collect();
    set.extend(('\u{0410}'..='\u{044F}').chain(['\u{0401}', '\u{0451}']));
    set.extend([
        '\u{00A0}', // неразрывный пробел
        '\u{00AD}', // мягкий перенос
        '«', '»', '„', '“', '”', '‘', '’', '–', '—', '…', '№', '§',
    ]);
    set.sort_unstable();
    set.dedup();
    set
}

/// Расширенный набор (только для сведения, критерием приёмки не является).
pub fn extended_set() -> Vec<char> {
    let mut set = vec![
        '°', '±', '×', '÷', '•', '·', '©', '®', '™', '‰', '€', '₽', '≤', '≥', '≠', '′', '″', '¶',
        '\u{2010}', '\u{2011}', '\u{2212}', '½', '¼', '¾', '²', '³', 'µ', '\u{2116}', '\u{202F}',
        '\u{2009}',
    ];
    set.sort_unstable();
    set.dedup();
    set
}

/// Вертикальные метрики шрифта (в единицах шрифта).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerticalMetrics {
    pub hhea_ascender: i16,
    pub hhea_descender: i16,
    pub hhea_line_gap: i16,
    pub win_ascent: u16,
    pub win_descent: u16,
    pub typo_ascender: i16,
    pub typo_descender: i16,
    pub typo_line_gap: i16,
}

/// Ширины символов одного файла шрифта (только запрошенные символы).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WidthTable {
    pub family: String,
    pub style: Style,
    pub file: String,
    pub sha256: String,
    pub version: String,
    pub units_per_em: u16,
    pub vertical: VerticalMetrics,
    /// `U+0410` → advance width; отсутствующий в cmap символ не попадает в таблицу.
    pub advances: BTreeMap<String, u16>,
}

/// Ключ символа в таблице: `U+0410`.
pub fn char_key(c: char) -> String {
    format!("U+{:04X}", u32::from(c))
}

/// SHA-256 в нижнем регистре.
pub fn sha256_hex(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Читает файл целиком.
pub fn read_file(path: &Path) -> Result<Vec<u8>, MetricsError> {
    std::fs::read(path).map_err(|source| MetricsError::Io {
        path: path.display().to_string(),
        source,
    })
}

fn name_string(face: &ttf_parser::Face<'_>, id: u16) -> String {
    face.names()
        .into_iter()
        .filter(|n| n.name_id == id)
        .find_map(|n| n.to_string())
        .unwrap_or_default()
}

/// Сведения о правах из таблицы `name`: (ID 0 copyright, ID 13 license, ID 14 license URL).
pub fn license_info(data: &[u8]) -> Result<(String, String, String), MetricsError> {
    let face = ttf_parser::Face::parse(data, 0).map_err(|e| MetricsError::Parse {
        path: String::new(),
        reason: e.to_string(),
    })?;
    Ok((
        name_string(&face, 0),
        name_string(&face, 13),
        name_string(&face, 14),
    ))
}

/// Права встраивания из `OS/2.fsType` (OpenType spec): значение и расшифровка.
pub fn embedding_info(data: &[u8]) -> Result<(u16, String), MetricsError> {
    let face = ttf_parser::Face::parse(data, 0).map_err(|e| MetricsError::Parse {
        path: String::new(),
        reason: e.to_string(),
    })?;
    let fs_type = face
        .raw_face()
        .table(ttf_parser::Tag::from_bytes(b"OS/2"))
        .and_then(|t| t.get(8..10))
        .map_or(0, |b| u16::from_be_bytes([b[0], b[1]]));
    let mut parts = vec![
        match fs_type & 0x000F {
            0 => "Installable (без ограничений)",
            2 => "Restricted License (встраивание запрещено)",
            4 => "Preview & Print (документ со шрифтом — только просмотр и печать)",
            8 => "Editable (документ со шрифтом можно редактировать)",
            _ => "нестандартное значение",
        }
        .to_owned(),
    ];
    if fs_type & 0x0100 != 0 {
        parts.push("No subsetting".to_owned());
    }
    if fs_type & 0x0200 != 0 {
        parts.push("Bitmap embedding only".to_owned());
    }
    Ok((fs_type, parts.join("; ")))
}

/// Строит таблицу ширин для набора символов.
pub fn width_table(
    family: &str,
    style: Style,
    file_name: &str,
    data: &[u8],
    chars: &[char],
) -> Result<WidthTable, MetricsError> {
    let face = ttf_parser::Face::parse(data, 0).map_err(|e| MetricsError::Parse {
        path: file_name.to_owned(),
        reason: e.to_string(),
    })?;
    let mut advances = BTreeMap::new();
    for &c in chars {
        if let Some(gid) = face.glyph_index(c) {
            let adv = face.glyph_hor_advance(gid).unwrap_or(0);
            advances.insert(char_key(c), adv);
        }
    }
    let os2 = face.tables().os2;
    let vertical = VerticalMetrics {
        hhea_ascender: face.tables().hhea.ascender,
        hhea_descender: face.tables().hhea.descender,
        hhea_line_gap: face.tables().hhea.line_gap,
        win_ascent: os2.map_or(0, |t| t.windows_ascender() as u16),
        win_descent: os2.map_or(0, |t| t.windows_descender().unsigned_abs()),
        typo_ascender: os2.map_or(0, |t| t.typographic_ascender()),
        typo_descender: os2.map_or(0, |t| t.typographic_descender()),
        typo_line_gap: os2.map_or(0, |t| t.typographic_line_gap()),
    };
    Ok(WidthTable {
        family: family.to_owned(),
        style,
        file: file_name.to_owned(),
        sha256: sha256_hex(data),
        version: name_string(&face, 5),
        units_per_em: face.units_per_em(),
        vertical,
        advances,
    })
}

/// Размер 14 пт в EMU (1 пт = 12 700 EMU, ADR-0001 п. 3).
pub const SIZE_14PT_EMU: i64 = 14 * 12_700;

/// Ширина символа при кегле 14 пт в EMU (округление вниз).
pub fn advance_emu_14pt(advance: u16, units_per_em: u16) -> i64 {
    i64::from(advance) * SIZE_14PT_EMU / i64::from(units_per_em.max(1))
}

/// Расхождение по одному символу.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Mismatch {
    pub ch: char,
    pub key: String,
    /// Ширина эталона в единицах эталона.
    pub reference: u16,
    /// Ширина кандидата в единицах кандидата.
    pub candidate: u16,
    /// Разница при 14 пт в EMU (кандидат − эталон).
    pub diff_emu_14pt: i64,
}

/// Итог сравнения одного начертания.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleComparison {
    pub style: Style,
    pub checked: usize,
    pub missing_in_reference: Vec<char>,
    pub missing_in_candidate: Vec<char>,
    pub mismatches: Vec<Mismatch>,
    pub max_abs_diff_emu_14pt: i64,
}

impl StyleComparison {
    /// Нет ни расхождений, ни пропусков в кандидате.
    pub fn is_exact(&self) -> bool {
        self.mismatches.is_empty() && self.missing_in_candidate.is_empty()
    }
}

/// Сравнивает таблицы ширин по набору символов. Ширины считаются совпадающими, если равны
/// в долях кегля точно: `a_c · upm_r == a_r · upm_c` (целочисленно, без округления).
pub fn compare(reference: &WidthTable, candidate: &WidthTable, chars: &[char]) -> StyleComparison {
    let mut out = StyleComparison {
        style: reference.style,
        checked: 0,
        missing_in_reference: Vec::new(),
        missing_in_candidate: Vec::new(),
        mismatches: Vec::new(),
        max_abs_diff_emu_14pt: 0,
    };
    for &c in chars {
        let key = char_key(c);
        let r = reference.advances.get(&key).copied();
        let k = candidate.advances.get(&key).copied();
        match (r, k) {
            (None, _) => out.missing_in_reference.push(c),
            (Some(_), None) => out.missing_in_candidate.push(c),
            (Some(r), Some(k)) => {
                out.checked += 1;
                let lhs = u64::from(k) * u64::from(reference.units_per_em);
                let rhs = u64::from(r) * u64::from(candidate.units_per_em);
                if lhs != rhs {
                    let diff = advance_emu_14pt(k, candidate.units_per_em)
                        - advance_emu_14pt(r, reference.units_per_em);
                    out.max_abs_diff_emu_14pt = out.max_abs_diff_emu_14pt.max(diff.abs());
                    out.mismatches.push(Mismatch {
                        ch: c,
                        key,
                        reference: r,
                        candidate: k,
                        diff_emu_14pt: diff,
                    });
                }
            }
        }
    }
    out
}

/// Суммарная ширина строки (без кернинга) при 14 пт в EMU; символы без глифа пропускаются.
pub fn text_width_emu_14pt(table: &WidthTable, text: &str) -> i64 {
    let units: i64 = text
        .chars()
        .filter_map(|c| table.advances.get(&char_key(c)).copied())
        .map(i64::from)
        .sum();
    units * SIZE_14PT_EMU / i64::from(table.units_per_em.max(1))
}

/// Загружает JSON с таблицей ширин.
pub fn load_table(path: &Path) -> Result<WidthTable, MetricsError> {
    let data = read_file(path)?;
    serde_json::from_slice(&data).map_err(|source| MetricsError::Json {
        path: path.display().to_string(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn working_set_covers_adr_0002() {
        let set = working_set();
        for c in [
            'А', 'я', 'Ё', 'ё', 'A', 'z', '0', '9', '«', '»', '„', '“', '–', '—', '№', '§',
        ] {
            assert!(set.contains(&c), "нет символа {c}");
        }
        assert!(set.contains(&'\u{00A0}'));
        assert!(set.contains(&'\u{00AD}'));
        // 95 ASCII + 64 кириллица + Ёё + 14 дополнительных.
        assert_eq!(set.len(), 95 + 64 + 2 + 14);
    }

    #[test]
    fn compare_scales_units_per_em() {
        let mk = |upm: u16, adv: u16| WidthTable {
            family: String::new(),
            style: Style::Regular,
            file: String::new(),
            sha256: String::new(),
            version: String::new(),
            units_per_em: upm,
            vertical: VerticalMetrics {
                hhea_ascender: 0,
                hhea_descender: 0,
                hhea_line_gap: 0,
                win_ascent: 0,
                win_descent: 0,
                typo_ascender: 0,
                typo_descender: 0,
                typo_line_gap: 0,
            },
            advances: BTreeMap::from([(char_key('a'), adv)]),
        };
        assert!(compare(&mk(2048, 1024), &mk(1000, 500), &['a']).is_exact());
        let c = compare(&mk(2048, 1024), &mk(1000, 501), &['a', 'b']);
        assert_eq!(c.mismatches.len(), 1);
        assert_eq!(c.missing_in_reference, vec!['b']);
    }
}
