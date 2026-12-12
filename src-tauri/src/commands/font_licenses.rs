//! Команда `font_licenses`: поставляемые шрифты и тексты их лицензий для окна «О программе»
//! (план этапа 0, S0-09; ADR-0002; OFL 1.1 требует прикладывать к шрифтам уведомление о
//! правах и текст лицензии).
//!
//! Тексты читаются из ресурсов пакета (`bundle.resources` в `tauri.conf.json`: каталог
//! [`RESOURCE_DIR`] внутри каталога ресурсов приложения). Имена файлов фиксированы в
//! [`FONT_LICENSES`]; аргументов команда не принимает, путей от интерфейса нет (SHELL-1).

use std::io::Read;
use std::path::Path;

use serde::Serialize;

use crate::{CoreError, ErrorCode};

/// Каталог текстов лицензий шрифтов внутри каталога ресурсов приложения. Совпадает с
/// назначением в `bundle.resources` (проверяет `tests/bundle_config.rs`).
pub const RESOURCE_DIR: &str = "licenses/fonts";

/// Наибольший размер файла лицензии, байты (тексты OFL — около 4,5 КБ). Защита от
/// подменённого или повреждённого файла в каталоге установки.
pub const MAX_LICENSE_BYTES: u64 = 64 * 1024;

/// Описание поставляемого шрифта (статическая часть).
#[derive(Debug, Clone, Copy)]
pub struct FontLicenseSpec {
    /// Гарнитуры, на которые распространяется файл лицензии.
    pub families: &'static [&'static str],
    pub version: &'static str,
    pub license: &'static str,
    /// Имя файла в [`RESOURCE_DIR`] (и в `assets/fonts/`).
    pub file_name: &'static str,
}

/// Поставляемые шрифты (`assets/fonts/LICENSES.md`). Каждая гарнитура набора шрифтов
/// раскладки должна быть здесь — проверяет тест `covers_all_bundled_families`.
pub const FONT_LICENSES: &[FontLicenseSpec] = &[
    FontLicenseSpec {
        families: &["PT Astra Serif"],
        version: "1.003",
        license: "SIL Open Font License 1.1",
        file_name: "OFL-PTAstraSerif.txt",
    },
    FontLicenseSpec {
        families: &["Liberation Sans", "Liberation Mono"],
        version: "2.1.5",
        license: "SIL Open Font License 1.1",
        file_name: "OFL-Liberation.txt",
    },
];

/// Шрифт и его лицензия.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "ts"), derive(ts_rs::TS))]
#[serde(rename_all = "camelCase")]
pub struct FontLicense {
    /// Гарнитуры, например «Liberation Sans», «Liberation Mono».
    pub families: Vec<String>,
    pub version: String,
    /// Название лицензии, например «SIL Open Font License 1.1».
    pub license: String,
    /// Уведомление о правах — первый абзац файла лицензии.
    pub notice: String,
    /// Полный текст файла лицензии (уведомление о правах и текст OFL).
    pub text: String,
}

/// Ответ `font_licenses`: поставляемые шрифты в порядке [`FONT_LICENSES`]. Чтение файлов
/// идёт в пуле блокирующих задач, а не в потоке асинхронного рантайма или главном потоке.
#[tauri::command]
pub async fn font_licenses<R: tauri::Runtime>(
    app: tauri::AppHandle<R>,
) -> Result<Vec<FontLicense>, CoreError> {
    use tauri::Manager;
    let result = match app.path().resource_dir() {
        Ok(dir) => {
            let dir = dir.join(RESOURCE_DIR);
            tauri::async_runtime::spawn_blocking(move || read_all(&dir))
                .await
                .unwrap_or_else(|_| Err(CoreError::internal()))
        }
        Err(_) => Err(not_found()),
    };
    super::traced("font_licenses", result)
}

/// Читает все лицензии из каталога `dir`.
pub fn read_all(dir: &Path) -> Result<Vec<FontLicense>, CoreError> {
    FONT_LICENSES
        .iter()
        .map(|spec| read_one(dir, spec))
        .collect()
}

fn read_one(dir: &Path, spec: &FontLicenseSpec) -> Result<FontLicense, CoreError> {
    let text = read_text(&dir.join(spec.file_name))?;
    let notice = notice(&text).ok_or_else(damaged)?;
    Ok(FontLicense {
        families: spec.families.iter().map(|f| (*f).to_owned()).collect(),
        version: spec.version.to_owned(),
        license: spec.license.to_owned(),
        notice,
        text,
    })
}

/// Текст файла: не больше [`MAX_LICENSE_BYTES`], UTF-8, переводы строк — LF.
fn read_text(path: &Path) -> Result<String, CoreError> {
    let file = std::fs::File::open(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => not_found(),
        _ => CoreError::from(e),
    })?;
    let mut bytes = Vec::new();
    file.take(MAX_LICENSE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(CoreError::from)?;
    if bytes.len() as u64 > MAX_LICENSE_BYTES {
        return Err(damaged());
    }
    let text = String::from_utf8(bytes).map_err(|_| damaged())?;
    Ok(text.replace("\r\n", "\n"))
}

/// Уведомление о правах: первый абзац (до пустой строки), должен содержать «Copyright».
pub fn notice(text: &str) -> Option<String> {
    let first = text.split("\n\n").next()?.trim();
    first.contains("Copyright").then(|| first.to_owned())
}

fn not_found() -> CoreError {
    CoreError::new(
        ErrorCode::NotFound,
        "Не найдены тексты лицензий шрифтов. Переустановите программу",
    )
}

fn damaged() -> CoreError {
    CoreError::new(
        ErrorCode::Io,
        "Файл лицензии шрифта повреждён. Переустановите программу",
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn assets() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../assets/fonts")
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("rdk-font-licenses-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn reads_repository_licenses() {
        let all = read_all(&assets()).unwrap();
        assert_eq!(all.len(), FONT_LICENSES.len());
        let pt = &all[0];
        assert_eq!(pt.families, ["PT Astra Serif"]);
        assert!(pt.notice.starts_with("Copyright (c) 2016, RPA RusBITech"));
        assert!(pt.notice.contains("Reserved Font Name PT Astra Serif"));
        let lib = &all[1];
        assert!(lib.notice.contains("Google Corporation"));
        assert!(lib.notice.contains("Red Hat, Inc."));
        for l in &all {
            assert_eq!(l.license, "SIL Open Font License 1.1");
            assert!(l.text.starts_with(&l.notice));
            assert!(
                l.text
                    .contains("SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007")
            );
            assert!(l.text.contains("DISCLAIMER"), "полный текст OFL");
            assert!(!l.text.contains('\r'));
        }
    }

    /// Все гарнитуры набора шрифтов раскладки описаны в `FONT_LICENSES`, и наоборот.
    #[test]
    fn covers_all_bundled_families() {
        let mut bundled: Vec<String> = rdk_layout::font_set()
            .unwrap()
            .family_names()
            .map(str::to_owned)
            .collect();
        let mut licensed: Vec<String> = FONT_LICENSES
            .iter()
            .flat_map(|s| s.families.iter().map(|f| (*f).to_owned()))
            .collect();
        bundled.sort();
        licensed.sort();
        assert_eq!(bundled, licensed);
    }

    /// Версии и гарнитуры в `FONT_LICENSES` совпадают с заголовками разделов
    /// `assets/fonts/LICENSES.md` (например, «## PT Astra Serif 1.003»): при замене шрифта
    /// расхождение ловится здесь.
    #[test]
    fn versions_match_licenses_md() {
        let md = std::fs::read_to_string(assets().join("LICENSES.md")).unwrap();
        let headings: Vec<&str> = md
            .lines()
            .filter_map(|l| l.strip_prefix("## "))
            .map(str::trim)
            .collect();
        for spec in FONT_LICENSES {
            let found = headings.iter().any(|h| {
                h.ends_with(&format!(" {}", spec.version))
                    && spec.families.iter().all(|f| h.contains(f))
            });
            assert!(
                found,
                "{:?} {}: нет такого раздела в LICENSES.md ({headings:?})",
                spec.families, spec.version
            );
        }
    }

    #[test]
    fn missing_file_is_not_found_without_path() {
        let dir = scratch("missing");
        let e = read_all(&dir).unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
        assert!(!e.message.contains("rdk-font-licenses"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn oversized_or_invalid_file_is_rejected() {
        let dir = scratch("bad");
        for spec in FONT_LICENSES {
            std::fs::copy(assets().join(spec.file_name), dir.join(spec.file_name)).unwrap();
        }
        let first = dir.join(FONT_LICENSES[0].file_name);

        std::fs::write(&first, vec![b'a'; (MAX_LICENSE_BYTES + 1) as usize]).unwrap();
        assert_eq!(read_all(&dir).unwrap_err().code, ErrorCode::Io);

        std::fs::write(&first, [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(read_all(&dir).unwrap_err().code, ErrorCode::Io);

        std::fs::write(&first, "no notice here\n\nbody").unwrap();
        assert_eq!(read_all(&dir).unwrap_err().code, ErrorCode::Io);

        std::fs::write(&first, "Copyright (c) X\r\n\r\nbody\r\n").unwrap();
        let ok = read_all(&dir).unwrap();
        assert_eq!(ok[0].notice, "Copyright (c) X");
        assert_eq!(ok[0].text, "Copyright (c) X\n\nbody\n");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn serializes_in_contract_shape() {
        let l = FontLicense {
            families: vec!["A".into()],
            version: "1".into(),
            license: "OFL".into(),
            notice: "Copyright".into(),
            text: "Copyright\n".into(),
        };
        assert_eq!(
            serde_json::to_value(&l).unwrap(),
            serde_json::json!({
                "families": ["A"], "version": "1", "license": "OFL",
                "notice": "Copyright", "text": "Copyright\n"
            })
        );
    }
}
