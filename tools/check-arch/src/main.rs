//! `check-arch` — запуск архитектурных проверок по `cargo metadata` (план этапа 0, S0-07).
//!
//! Код выхода 0 — нарушений нет, 1 — есть нарушения, 2 — проверку не удалось выполнить.

#![forbid(unsafe_code)]

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use rdk_tool_check_arch::{NETWORK_PACKAGE, Package, check_deps, find_network, has_forbid_unsafe};
use serde_json::Value;

fn main() -> ExitCode {
    match run() {
        Ok(errors) if errors.is_empty() => {
            let _ = writeln!(std::io::stdout(), "check-arch: нарушений нет");
            ExitCode::SUCCESS
        }
        Ok(errors) => {
            for e in &errors {
                eprintln!("check-arch: {e}");
            }
            eprintln!("check-arch: нарушений — {}", errors.len());
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("check-arch: ошибка выполнения: {e}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<Vec<String>, String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--no-deps", "--locked"])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo metadata: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let meta: Value =
        serde_json::from_slice(&out.stdout).map_err(|e| format!("cargo metadata: {e}"))?;
    let pkgs = meta["packages"].as_array().ok_or("нет packages")?;
    let members: Vec<&str> = pkgs.iter().filter_map(|p| p["name"].as_str()).collect();

    let mut errors = Vec::new();
    let mut packages = Vec::new();
    for p in pkgs {
        let name = p["name"].as_str().ok_or("пакет без имени")?;
        let deps = p["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|d| d["name"].as_str())
            .filter(|d| {
                *d != name && (members.contains(d) || *d == "tauri" || d.starts_with("tauri-"))
            })
            .map(str::to_string)
            .collect();
        packages.push(Package {
            name: name.to_string(),
            deps,
        });

        for t in p["targets"].as_array().into_iter().flatten() {
            let kind = t["kind"][0].as_str().unwrap_or("");
            if !matches!(kind, "lib" | "bin" | "example" | "proc-macro") {
                continue;
            }
            let path = t["src_path"].as_str().ok_or("цель без src_path")?;
            let src = read(Path::new(path))?;
            if !has_forbid_unsafe(&src) {
                errors.push(format!("{path}: нет #![forbid(unsafe_code)] (ТЗ 4.2)"));
            }
        }

        // Сам инструмент содержит сетевые шаблоны как данные — его не сканируем.
        if name != NETWORK_PACKAGE && name != env!("CARGO_PKG_NAME") {
            let manifest = p["manifest_path"].as_str().ok_or("нет manifest_path")?;
            let dir = Path::new(manifest).parent().ok_or("нет каталога пакета")?;
            let mut files = Vec::new();
            collect_rs(dir, &mut files)?;
            for f in files {
                let src = read(&f)?;
                for (line, pat) in find_network(&src) {
                    errors.push(format!(
                        "{}:{line}: `{pat}` — сеть разрешена только в {NETWORK_PACKAGE} (SHELL-3)",
                        f.display()
                    ));
                }
            }
        }
    }
    errors.extend(check_deps(&packages));
    Ok(errors)
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Все `.rs` пакета, кроме `target/` и вложенных каталогов-источников данных.
fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            let skip = path
                .file_name()
                .is_some_and(|n| n == "target" || n == "node_modules" || n == "gen");
            if !skip {
                collect_rs(&path, out)?;
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
    Ok(())
}
