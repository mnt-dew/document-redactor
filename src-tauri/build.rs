// Явный список команд приложения: каждая команда должна быть разрешена в capabilities
// (ADR-0003 п. 4–5, SHELL-1).
fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(&["app_info"])),
    )
    .unwrap_or_else(|e| {
        // build-скрипт: сообщение об ошибке через stderr и ненулевой код выхода.
        eprintln!("tauri-build: {e:#}");
        std::process::exit(1);
    });
}
