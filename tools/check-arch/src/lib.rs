//! `rdk-tool-check-arch` — проверка архитектурных правил рабочего пространства.
//!
//! План этапа 0, S0-07; ADR-0004 п. 1. Три проверки:
//! 1. связи между crates рабочего пространства — по таблице плана этапа 0, п. 2.1;
//! 2. `#![forbid(unsafe_code)]` в каждом корневом файле (lib, bin, example) — ТЗ 4.2;
//! 3. нет прямых сетевых вызовов вне `rdk-ai` (SHELL-3): cargo-deny видит только
//!    зависимости, а `std::net` — часть стандартной библиотеки.
//!
//! Логика — здесь, без ввода-вывода, чтобы каждую проверку можно было испытать тестом.
//! Чтение `cargo metadata` и файлов — в `main.rs`.

#![forbid(unsafe_code)]

/// Пакет рабочего пространства в том объёме, что нужен проверкам.
#[derive(Debug, Clone)]
pub struct Package {
    /// Имя пакета (`rdk-model`).
    pub name: String,
    /// Зависимости на другие пакеты рабочего пространства и на `tauri*`, кроме самого себя.
    pub deps: Vec<String>,
}

/// Кому от кого можно зависеть.
enum Allowed {
    /// Только перечисленные crates ядра.
    Only(&'static [&'static str]),
    /// Любые crates ядра `crates/*`, без Tauri (утилиты `tools/*`).
    AnyCore,
    /// Любые crates ядра и Tauri (оболочка `src-tauri`).
    AnyCoreAndTauri,
}

/// Таблица плана этапа 0, п. 2.1. Изменения — только через architect.
fn allowed(name: &str) -> Option<Allowed> {
    use Allowed::{AnyCore, AnyCoreAndTauri, Only};
    Some(match name {
        "rdk-lang" | "rdk-security" | "rdk-model" => Only(&[]),
        "rdk-parser" | "rdk-diff" | "rdk-validate" | "rdk-consolidate" => {
            Only(&["rdk-model", "rdk-lang"])
        }
        "rdk-drafting" => Only(&["rdk-model", "rdk-diff", "rdk-lang"]),
        "rdk-generator" => Only(&["rdk-model", "rdk-drafting", "rdk-lang"]),
        "rdk-layout" | "rdk-ocr" => Only(&["rdk-model"]),
        "rdk-storage" => Only(&["rdk-model", "rdk-security"]),
        "rdk-io-docx" => Only(&["rdk-model", "rdk-parser"]),
        "rdk-io-pdf" => Only(&["rdk-model", "rdk-parser", "rdk-layout"]),
        "rdk-ai" => Only(&["rdk-model", "rdk-lang"]),
        "redakcia-app" => AnyCoreAndTauri,
        n if n.starts_with("rdk-tool-") => AnyCore,
        _ => return None,
    })
}

fn is_tauri(name: &str) -> bool {
    name == "tauri" || name.starts_with("tauri-")
}

/// Проверка 1: связи между crates. Возвращает список нарушений.
#[must_use]
pub fn check_deps(packages: &[Package]) -> Vec<String> {
    let mut errors = Vec::new();
    for p in packages {
        let Some(rule) = allowed(&p.name) else {
            errors.push(format!(
                "{}: пакета нет в таблице связей (план этапа 0, п. 2.1) — добавить через architect",
                p.name
            ));
            continue;
        };
        for d in &p.deps {
            let ok = match rule {
                Allowed::Only(list) => list.contains(&d.as_str()),
                Allowed::AnyCore => d.starts_with("rdk-") && !d.starts_with("rdk-tool-"),
                Allowed::AnyCoreAndTauri => {
                    (d.starts_with("rdk-") && !d.starts_with("rdk-tool-")) || is_tauri(d)
                }
            };
            if !ok {
                errors.push(format!(
                    "{} -> {d}: связь запрещена таблицей п. 2.1",
                    p.name
                ));
            }
        }
    }
    errors
}

/// Проверка 2: в корневом файле crate есть `#![forbid(unsafe_code)]`.
#[must_use]
pub fn has_forbid_unsafe(source: &str) -> bool {
    source
        .lines()
        .map(str::trim)
        .any(|l| l.replace(' ', "") == "#![forbid(unsafe_code)]")
}

/// Что считается прямым сетевым вызовом.
const NET_PATTERNS: &[&str] = &[
    "std::net",
    "core::net",
    "tokio::net",
    "async_std::net",
    "TcpStream",
    "TcpListener",
    "UdpSocket",
];

/// Проверка 3: строки исходника с сетевыми вызовами (номер строки с 1, шаблон).
/// Комментарии (`//`, `///`, `//!`) пропускаются.
#[must_use]
pub fn find_network(source: &str) -> Vec<(usize, &'static str)> {
    let mut hits = Vec::new();
    for (i, line) in source.lines().enumerate() {
        let code = line.split("//").next().unwrap_or("");
        for pat in NET_PATTERNS {
            if code.contains(pat) {
                hits.push((i + 1, *pat));
            }
        }
    }
    hits
}

/// Пакет, которому сеть разрешена (SHELL-3).
pub const NETWORK_PACKAGE: &str = "rdk-ai";

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(name: &str, deps: &[&str]) -> Package {
        Package {
            name: name.into(),
            deps: deps.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    #[test]
    fn deps_allowed() {
        let ps = [
            pkg("rdk-model", &[]),
            pkg("rdk-io-pdf", &["rdk-model", "rdk-parser", "rdk-layout"]),
            pkg("redakcia-app", &["rdk-model", "tauri", "tauri-build"]),
            pkg("rdk-tool-x", &["rdk-layout"]),
        ];
        assert!(check_deps(&ps).is_empty());
    }

    #[test]
    fn deps_forbidden_edge() {
        let e = check_deps(&[pkg("rdk-model", &["rdk-lang"])]);
        assert_eq!(e.len(), 1, "{e:?}");
    }

    #[test]
    fn deps_tauri_outside_shell() {
        assert_eq!(check_deps(&[pkg("rdk-layout", &["tauri"])]).len(), 1);
        assert_eq!(check_deps(&[pkg("rdk-tool-x", &["tauri"])]).len(), 1);
    }

    #[test]
    fn deps_tool_or_shell_not_allowed_as_dependency() {
        assert_eq!(check_deps(&[pkg("rdk-tool-x", &["rdk-tool-y"])]).len(), 1);
        assert_eq!(check_deps(&[pkg("rdk-tool-x", &["redakcia-app"])]).len(), 1);
    }

    #[test]
    fn deps_unknown_package() {
        assert_eq!(check_deps(&[pkg("rdk-new", &[])]).len(), 1);
    }

    #[test]
    fn forbid_detected() {
        assert!(has_forbid_unsafe("//! doc\n\n#![forbid(unsafe_code)]\n"));
        assert!(!has_forbid_unsafe("#![deny(unsafe_code)]\n"));
        assert!(!has_forbid_unsafe("// #![forbid(unsafe_code)]\n"));
    }

    #[test]
    fn network_detected() {
        let src = "use std::net::TcpStream;\n// std::net в комментарии\nlet x = 1; // UdpSocket\n";
        let hits = find_network(src);
        assert!(hits.iter().all(|(l, _)| *l == 1), "{hits:?}");
        assert!(!hits.is_empty());
        assert!(find_network("use tokio::net;").len() == 1);
    }
}
