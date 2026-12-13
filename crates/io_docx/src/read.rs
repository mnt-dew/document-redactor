//! Импорт DOCX: `read_docx` (план этапа 1, 3.2; S1-13). Собирает части пакета в
//! `SourceDocument`: тема → стили → нумерация → параметры совместимости → содержимое.
//! Сноски, колонтитулы, изображения, исправления и примечания — S1-14.

use std::collections::BTreeMap;

use rdk_model::container::Limits;
use rdk_model::{
    Asset, AssetId, ImportWarning, ImportWarningCode as W, SourceDocument, StyleProfile,
};

use crate::body::{BodyEnv, TrackedChanges, read_content};
use crate::compat::{read_compat, read_even_and_odd_headers};
use crate::error::{DocxError, OpcProblem};
use crate::numbering::{Numbering, read_numbering};
use crate::opc::{Package, Target};
use crate::props::{ThemeFonts, read_theme_fonts};
use crate::styles::{ImportedStyles, read_styles};
use crate::warnings::Warnings;

const REL_BASE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";

/// Параметры чтения DOCX.
#[derive(Debug, Clone, Default)]
pub struct DocxReadOptions {
    /// Лимиты контейнера (ADR-0005).
    pub limits: Limits,
    /// Что делать с непринятыми исправлениями.
    pub tracked_changes: TrackedChanges,
}

/// Результат импорта DOCX.
#[derive(Debug, Clone)]
pub struct DocxImport {
    /// Содержимое для распознавания структуры.
    pub source: SourceDocument,
    /// Профиль оформления документа (стили как в файле).
    pub styles: StyleProfile,
    /// Вложения: изображения, на которые ссылаются абзацы тела, сносок и колонтитулов (S1-14).
    pub assets: BTreeMap<AssetId, Asset>,
    /// Предупреждения: по одному на код.
    pub warnings: Vec<ImportWarning>,
    /// Число исправлений (`w:ins`/`w:del`/`w:moveFrom`/`w:moveTo`). В режиме
    /// [`TrackedChanges::Fail`] оболочка при `> 0` спрашивает пользователя.
    pub tracked_changes_found: u32,
}

/// Читает DOCX из байтов.
///
/// # Errors
/// [`DocxError`]: контейнер (`limits_exceeded`/`corrupted`), формат (`unsupported_format`),
/// повреждённый XML основных частей, лимиты содержимого.
pub fn read_docx(bytes: &[u8], opts: &DocxReadOptions) -> Result<DocxImport, DocxError> {
    let mut pkg = Package::open(bytes, &opts.limits)?;
    let mut warn = Warnings::default();
    let main = pkg.main_part().to_owned();

    // Тема — только по связи `/relationships/theme` от основной части; ошибка = «темы нет».
    let theme = match first_part(&mut pkg, &main, "theme")? {
        Some(name) => match pkg.read_xml_part(&name) {
            Ok(xml) => read_theme_fonts(&xml).unwrap_or_else(|_| {
                warn.one(W::ThemeMissing);
                ThemeFonts::default()
            }),
            Err(
                DocxError::Xml { .. }
                | DocxError::Opc {
                    problem: OpcProblem::MissingPart,
                    ..
                },
            ) => {
                warn.one(W::ThemeMissing);
                ThemeFonts::default()
            }
            Err(e) => return Err(e),
        },
        None => ThemeFonts::default(),
    };

    let styles = match first_part(&mut pkg, &main, "styles")? {
        Some(name) => {
            let xml = pkg.read_xml_part(&name)?;
            read_styles(&xml, &theme).map_err(|e| DocxError::xml(e, &name))?
        }
        None => ImportedStyles::default(),
    };
    warn.styles(&styles.warnings);

    let numbering = match first_part(&mut pkg, &main, "numbering")? {
        Some(name) => {
            let xml = pkg.read_xml_part(&name)?;
            read_numbering(&xml, &styles, &theme).map_err(|e| DocxError::xml(e, &name))?
        }
        None => Numbering::default(),
    };
    warn.numbering(numbering.warnings());

    // Параметры совместимости: нечитаемые `settings.xml` — значения по умолчанию.
    let (compat, even_odd) = match first_part(&mut pkg, &main, "settings")? {
        Some(name) => match pkg.read_xml_part(&name).and_then(|xml| {
            let c = read_compat(&xml).map_err(|e| DocxError::xml(e, &name))?;
            let e = read_even_and_odd_headers(&xml).map_err(|e| DocxError::xml(e, &name))?;
            Ok((c, e))
        }) {
            Ok(c) => c,
            Err(DocxError::Xml { .. }) => {
                warn.one(W::PartUnreadable);
                (rdk_model::LayoutCompat::default(), false)
            }
            Err(e) => return Err(e),
        },
        None => (rdk_model::LayoutCompat::default(), false),
    };

    let env = BodyEnv {
        styles: &styles,
        theme: &theme,
        numbering: &numbering,
        mode: opts.tracked_changes,
    };
    let mut out = read_content(&mut pkg, &env, &mut warn)?;
    out.doc.compat = compat;
    out.doc.even_and_odd_headers = even_odd;

    warn.opc(pkg.warnings());
    warn.add(W::InvalidCharsRemoved, pkg.invalid_chars_removed());
    if pkg.is_strict() && !warn.has(W::StrictOoxml) {
        warn.one(W::StrictOoxml);
    }

    Ok(DocxImport {
        source: out.doc,
        styles: styles.profile,
        assets: out.assets,
        warnings: warn.finish(),
        tracked_changes_found: out.tracked_found,
    })
}

/// Первая внутренняя часть основной части по типу связи (`…/relationships/<kind>`).
fn first_part(pkg: &mut Package<'_>, main: &str, kind: &str) -> Result<Option<String>, DocxError> {
    let rels = pkg.related(main, &format!("{REL_BASE}{kind}"))?;
    Ok(rels.into_iter().find_map(|r| match r.target {
        Target::Internal(name) => Some(name),
        Target::External(_) => None,
    }))
}
