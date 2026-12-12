//! Приёмка S0-32: стресс-тест на процессах (2 и 8) на локальном диске во временном каталоге.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::process::Command;

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "rdk-storage-probe-{tag}-{}",
        rdk_storage::probe::unique_suffix()
    ));
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn stress(procs: u32, iters: u32) {
    let dir = temp_dir(&format!("p{procs}"));
    let out = Command::new(env!("CARGO_BIN_EXE_storage-probe"))
        .arg("stress")
        .arg("--dir")
        .arg(&dir)
        .args(["--procs", &procs.to_string(), "--iters", &iters.to_string()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("ПРОЙДЕНО"),
        "stdout: {stdout}\nstderr: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stress_2_processes() {
    stress(2, 50);
}

#[test]
fn stress_8_processes() {
    stress(8, 25);
}
