//! Контракт «ядро ↔ интерфейс» для TypeScript: типы из `ts-rs` и список команд
//! (ADR-0003 п. 1–2, 4; ТЗ 4.4).
//!
//! Сгенерированные файлы лежат в `ui/src/core/generated/` и коммитятся. Тест
//! `contract::tests::export_bindings` сверяет их с текущими типами Rust и падает, если
//! тип поменяли, а файлы не перегенерировали. Перегенерация (из корня репозитория):
//!
//! ```text
//! RDK_UPDATE_BINDINGS=1 cargo test -p redakcia-app export_bindings
//! ```
//!
//! В PowerShell: `$env:RDK_UPDATE_BINDINGS=1; cargo test -p redakcia-app export_bindings;
//! Remove-Item Env:RDK_UPDATE_BINDINGS`.

use ts_rs::{Config, ExportError, TS};

use crate::commands::app_info::{AppInfo, OsKind, WebviewEngine, WebviewInfo};
use crate::commands::font_licenses::FontLicense;
use crate::commands::proto_layout::{
    ProtoDocument, ProtoFont, ProtoLayoutDocument, ProtoParagraph, ProtoRun,
};
use crate::commands::proto_pdf::ProtoPdfExport;
use crate::commands::{APP_COMMANDS, PROTO_COMMANDS};
use crate::error::{CoreError, ErrorCode};
use rdk_layout::{
    Align, LayoutDelta, LayoutPatch, LayoutResult, LineBox, LineFont, PageGeometry, PageLayout,
    ParagraphInput, RunInput, Timings,
};
// Типы модели из контракта плана этапа 1, раздел 3.3 (S1-05), и вложенные в них.
use rdk_model::{
    CardLinks, CeId, CeKind, CeNumber, CeStatus, DocKind, DocRef, DocStatus, DocumentCard,
    Highlight, InsertStyle, LettersOverflow, NumberFormat, NumberSeparator, NumberSource,
    NumberSuffix, NumberWord, NumberingRules, PartyExtract, PartyKind, RunProps, RussianAlphabet,
    Underline, VertAlign,
};

/// Имя файла со списком команд в каталоге сгенерированных файлов.
pub const COMMANDS_FILE: &str = "commands.json";

/// Один сгенерированный файл: имя в каталоге `generated/` и содержимое (переводы строк — LF).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedFile {
    pub name: String,
    pub contents: String,
}

/// Ошибка генерации контракта.
#[derive(Debug, thiserror::Error)]
pub enum ContractError {
    #[error("ts-rs: {0}")]
    Export(#[from] ExportError),
    #[error("у типа {0} нет имени файла для экспорта")]
    NoOutputPath(&'static str),
}

/// Собирает все файлы контракта в детерминированном порядке (по имени файла).
///
/// Список типов явный: новый тип контракта (аргумент или ответ команды, в том числе
/// вложенный) нужно добавить сюда, иначе его файла не будет, а импорт из соседнего
/// сгенерированного файла не пройдёт `pnpm typecheck`.
///
/// Настройки `ts-rs` фиксированы (`Config::new()`, переменные окружения `TS_RS_*` не
/// читаются), чтобы вывод не зависел от машины.
pub fn render() -> Result<Vec<GeneratedFile>, ContractError> {
    let cfg = Config::new();
    let mut files = vec![
        type_file::<Align>(&cfg)?,
        type_file::<AppInfo>(&cfg)?,
        type_file::<CardLinks>(&cfg)?,
        type_file::<CeId>(&cfg)?,
        type_file::<CeKind>(&cfg)?,
        type_file::<CeNumber>(&cfg)?,
        type_file::<CeStatus>(&cfg)?,
        type_file::<CoreError>(&cfg)?,
        type_file::<DocKind>(&cfg)?,
        type_file::<DocRef>(&cfg)?,
        type_file::<DocStatus>(&cfg)?,
        type_file::<DocumentCard>(&cfg)?,
        type_file::<ErrorCode>(&cfg)?,
        type_file::<FontLicense>(&cfg)?,
        type_file::<Highlight>(&cfg)?,
        type_file::<InsertStyle>(&cfg)?,
        type_file::<LettersOverflow>(&cfg)?,
        type_file::<LayoutDelta>(&cfg)?,
        type_file::<LayoutPatch>(&cfg)?,
        type_file::<LayoutResult>(&cfg)?,
        type_file::<LineBox>(&cfg)?,
        type_file::<LineFont>(&cfg)?,
        type_file::<NumberFormat>(&cfg)?,
        type_file::<NumberSeparator>(&cfg)?,
        type_file::<NumberingRules>(&cfg)?,
        type_file::<NumberSource>(&cfg)?,
        type_file::<NumberSuffix>(&cfg)?,
        type_file::<NumberWord>(&cfg)?,
        type_file::<OsKind>(&cfg)?,
        type_file::<PageGeometry>(&cfg)?,
        type_file::<PageLayout>(&cfg)?,
        type_file::<ParagraphInput>(&cfg)?,
        type_file::<PartyExtract>(&cfg)?,
        type_file::<PartyKind>(&cfg)?,
        type_file::<RunInput>(&cfg)?,
        type_file::<RussianAlphabet>(&cfg)?,
        type_file::<RunProps>(&cfg)?,
        type_file::<ProtoDocument>(&cfg)?,
        type_file::<ProtoFont>(&cfg)?,
        type_file::<ProtoLayoutDocument>(&cfg)?,
        type_file::<ProtoParagraph>(&cfg)?,
        type_file::<ProtoPdfExport>(&cfg)?,
        type_file::<ProtoRun>(&cfg)?,
        type_file::<Timings>(&cfg)?,
        type_file::<Underline>(&cfg)?,
        type_file::<VertAlign>(&cfg)?,
        type_file::<WebviewEngine>(&cfg)?,
        type_file::<WebviewInfo>(&cfg)?,
        GeneratedFile {
            name: COMMANDS_FILE.to_owned(),
            contents: commands_json(),
        },
    ];
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(files)
}

fn type_file<T: TS + 'static>(cfg: &Config) -> Result<GeneratedFile, ContractError> {
    let name = T::output_path()
        .and_then(|p| p.to_str().map(str::to_owned))
        .ok_or(ContractError::NoOutputPath(std::any::type_name::<T>()))?;
    // Хвостовые пробелы ts-rs оставляет после полей с документацией — убираем, чтобы
    // файлы проходили `git diff --check`.
    let raw = T::export_to_string(cfg)?.replace("\r\n", "\n");
    let mut contents: String = raw.lines().map(|l| format!("{}\n", l.trim_end())).collect();
    if !raw.ends_with('\n') {
        contents.pop();
    }
    Ok(GeneratedFile { name, contents })
}

/// Все команды контракта: рабочие и прототипов. Контракт TS один для любой сборки
/// (не зависит от feature `proto`): обёртка прототипа в `api.ts` есть всегда, а интерфейс
/// показывает прототип только в режиме разработки.
fn contract_commands() -> Vec<&'static str> {
    let mut all: Vec<&str> = APP_COMMANDS.iter().chain(PROTO_COMMANDS).copied().collect();
    all.sort_unstable();
    all
}

/// `commands.json`: массив имён команд, по одному на строку.
fn commands_json() -> String {
    let sorted = contract_commands();
    let items: Vec<String> = sorted.iter().map(|c| format!("  \"{c}\"")).collect();
    format!("[\n{}\n]\n", items.join(",\n"))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    fn generated_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../ui/src/core/generated")
    }

    fn update_requested() -> bool {
        matches!(
            std::env::var("RDK_UPDATE_BINDINGS").as_deref(),
            Ok("1" | "true" | "yes")
        )
    }

    /// Файлы в каталоге сгенерированных типов (только `.ts` и `.json`).
    fn existing_files() -> BTreeSet<String> {
        let Ok(entries) = fs::read_dir(generated_dir()) else {
            return BTreeSet::new();
        };
        // Любые записи, без фильтра по расширению: посторонний `.js`/`.tsx` мог бы обойти
        // ESLint (каталог у него в ignores) и запрет SHELL-1 на импорт `@tauri-apps/*`.
        entries
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect()
    }

    /// Генерация (при `RDK_UPDATE_BINDINGS=1`) или сверка с закоммиченными файлами.
    #[test]
    fn export_bindings() {
        let files = render().unwrap();
        let dir = generated_dir();
        let expected: BTreeSet<String> = files.iter().map(|f| f.name.clone()).collect();

        if update_requested() {
            fs::create_dir_all(&dir).unwrap();
            for stale in existing_files().difference(&expected) {
                let path = dir.join(stale);
                if path.is_dir() {
                    fs::remove_dir_all(path).unwrap();
                } else {
                    fs::remove_file(path).unwrap();
                }
            }
            for f in &files {
                fs::write(dir.join(&f.name), &f.contents).unwrap();
            }
            return;
        }

        const HINT: &str = "Типы контракта устарели: изменились типы Rust или их \
            doc-комментарии `///` (они тоже попадают в контракт). Перегенерируйте: \
            RDK_UPDATE_BINDINGS=1 cargo test -p redakcia-app export_bindings \
            (PowerShell: $env:RDK_UPDATE_BINDINGS=1; cargo test -p redakcia-app \
            export_bindings; Remove-Item Env:RDK_UPDATE_BINDINGS) (ADR-0003 п. 2)";
        let mut problems = Vec::new();
        for f in &files {
            match fs::read_to_string(dir.join(&f.name)) {
                // Переводы строк нормализуем на случай core.autocrlf.
                Ok(actual) if actual.replace("\r\n", "\n") == f.contents => {}
                Ok(_) => problems.push(format!("{}: содержимое отличается", f.name)),
                Err(_) => problems.push(format!("{}: файла нет", f.name)),
            }
        }
        for extra in existing_files().difference(&expected) {
            problems.push(format!("{extra}: лишний файл"));
        }
        assert!(problems.is_empty(), "{HINT}\n{}", problems.join("\n"));
    }

    #[test]
    fn render_is_deterministic() {
        assert_eq!(render().unwrap(), render().unwrap());
    }

    /// ADR-0003 п. 3: 64-битные числа не должны превращаться в `bigint`.
    #[test]
    fn no_bigint_in_contract() {
        for f in render().unwrap() {
            assert!(
                !f.contents.contains("bigint"),
                "{}: bigint в контракте (ADR-0003 п. 3)",
                f.name
            );
        }
    }

    /// `names.rs`: имена — идентификаторы `[a-z0-9_]` (в JSON вставляются без
    /// экранирования), по алфавиту и без повторов.
    #[test]
    fn command_names_are_valid() {
        for c in contract_commands() {
            assert!(
                !c.is_empty()
                    && c.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_'),
                "недопустимое имя команды: {c:?}"
            );
        }
        for list in [APP_COMMANDS, PROTO_COMMANDS, crate::commands::COMMANDS] {
            assert!(
                list.windows(2).all(|w| w[0] < w[1]),
                "{list:?}: нужен алфавитный порядок без повторов"
            );
        }
        assert!(
            contract_commands().windows(2).all(|w| w[0] < w[1]),
            "APP_COMMANDS и PROTO_COMMANDS пересекаются"
        );
    }

    #[test]
    fn commands_json_lists_all_commands() {
        let json: Vec<String> = serde_json::from_str(&commands_json()).unwrap();
        let expected: Vec<String> = contract_commands()
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        assert_eq!(json, expected);
    }

    /// Зарегистрированные команды сборки: рабочие, а с feature `proto` — и прототипы.
    #[test]
    fn build_commands_match_feature() {
        let expected: Vec<&str> = if cfg!(feature = "proto") {
            contract_commands()
        } else {
            APP_COMMANDS.to_vec()
        };
        assert_eq!(crate::commands::COMMANDS, expected.as_slice());
    }
}
