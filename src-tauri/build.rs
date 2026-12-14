// Явный список команд приложения: каждая команда должна быть разрешена в capabilities
// (ADR-0003 п. 4–5, SHELL-1). Список — общий с ядром (src/commands/names.rs).
include!("src/commands/names.rs");

// Сообщения cargo передаются через stdout — это протокол build-скрипта.
#[allow(clippy::print_stdout)]
fn main() {
    println!("cargo:rerun-if-changed=src/commands/names.rs");
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .unwrap_or_else(|e| {
        // build-скрипт: сообщение об ошибке через stderr и ненулевой код выхода.
        eprintln!("tauri-build: {e:#}");
        std::process::exit(1);
    });
}
