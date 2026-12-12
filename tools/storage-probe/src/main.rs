//! `storage-probe` — утилита прототипа P-4 (RISK-4; план этапа 0, S0-32 и S0-33).
//!
//! Команды:
//! - `stress --dir <каталог> --procs <N> --iters <K>` — запустить N процессов, каждый K раз
//!   захватывает блокировку и увеличивает указатель; затем проверить, что обновления не
//!   потеряны, файлы целы, два владельца одновременно не писали. Код выхода 1 — проверка
//!   не пройдена. Каталог может быть на сетевой папке (S0-33): прогон идёт во вложенном
//!   `run-<суффикс>`, после успеха он удаляется (`--keep` — оставить).
//! - `worker --dir <каталог run> --id <i> --iters <K> --out <файл>` — один участник (вызывается
//!   из `stress`; для S0-33 можно запускать вручную на разных компьютерах).
//! - `hold --dir <каталог> [--interval-secs 60] [--count 0]` — захватить блокировку и делать
//!   heartbeat; `--count 0` — бесконечно. Прерывание (Ctrl+C) оставляет «зависшую» блокировку.
//! - `watch --dir <каталог> [--timeout-secs 600] [--poll-ms 1000] [--break]` — наблюдать за
//!   блокировкой по своим монотонным часам (COL-2); `--break` — снять зависшую и выйти.
#![forbid(unsafe_code)]

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::thread;
use std::time::{Duration, Instant};

use rdk_storage::probe::{
    self, Acquire, LOCK_FILE, LockInfo, ProbeError, StaleDetector, Staleness, WorkerReport,
};

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "ошибка: {e}");
            ExitCode::from(2)
        }
    }
}

/// Ошибка разбора аргументов — как [`ProbeError::Check`].
fn usage(msg: &str) -> ProbeError {
    ProbeError::Check(format!(
        "{msg}. Справка — в начале tools/storage-probe/src/main.rs"
    ))
}

fn arg<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

fn path_arg(args: &[String], name: &str) -> Result<PathBuf, ProbeError> {
    arg(args, name)
        .map(PathBuf::from)
        .ok_or_else(|| usage(&format!("не указан {name}")))
}

fn num_arg(args: &[String], name: &str, default: Option<u64>) -> Result<u64, ProbeError> {
    match arg(args, name) {
        Some(v) => v
            .parse()
            .map_err(|_| usage(&format!("{name}: ожидалось число"))),
        None => default.ok_or_else(|| usage(&format!("не указан {name}"))),
    }
}

fn u32_arg(args: &[String], name: &str) -> Result<u32, ProbeError> {
    u32::try_from(num_arg(args, name, None)?).map_err(|_| usage(&format!("{name}: слишком много")))
}

fn out(line: &str) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

fn run() -> Result<ExitCode, ProbeError> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("stress") => stress(&args),
        Some("worker") => {
            let report = probe::stress_worker(
                &path_arg(&args, "--dir")?,
                u32_arg(&args, "--id")?,
                u32_arg(&args, "--iters")?,
            )?;
            probe::atomic_write(&path_arg(&args, "--out")?, &report.encode())?;
            Ok(ExitCode::SUCCESS)
        }
        Some("hold") => hold(&args),
        Some("watch") => watch(&args),
        _ => Err(usage("команда: stress | worker | hold | watch")),
    }
}

fn io(op: &'static str, path: &Path) -> impl FnOnce(std::io::Error) -> ProbeError {
    let path = path.to_path_buf();
    move |source| ProbeError::Io { op, path, source }
}

fn stress(args: &[String]) -> Result<ExitCode, ProbeError> {
    let base = path_arg(args, "--dir")?;
    let procs = u32_arg(args, "--procs")?;
    let iters = u32_arg(args, "--iters")?;
    if procs == 0 || iters == 0 {
        return Err(usage("--procs и --iters должны быть не меньше 1"));
    }
    let keep = args.iter().any(|a| a == "--keep");
    let suffix = probe::unique_suffix();
    let run_dir = base.join(format!("run-{suffix}"));
    let reports_dir = base.join(format!("reports-{suffix}"));
    for d in [&run_dir, &reports_dir] {
        std::fs::create_dir_all(d).map_err(io("создание каталога", d))?;
    }
    let exe = std::env::current_exe().map_err(io("путь к программе", Path::new(".")))?;
    let started = Instant::now();
    let children = (0..procs)
        .map(|i| {
            Command::new(&exe)
                .arg("worker")
                .arg("--dir")
                .arg(&run_dir)
                .args(["--id", &i.to_string(), "--iters", &iters.to_string()])
                .arg("--out")
                .arg(reports_dir.join(format!("worker-{i}")))
                .spawn()
                .map_err(io("запуск участника", &exe))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut failed = 0;
    for mut c in children {
        if !c.wait().map_err(io("ожидание участника", &exe))?.success() {
            failed += 1;
        }
    }
    let elapsed = started.elapsed();
    if failed > 0 {
        out(&format!(
            "НЕ ПРОЙДЕНО: {failed} из {procs} участников завершились с ошибкой; каталог {}",
            run_dir.display()
        ));
        return Ok(ExitCode::FAILURE);
    }
    let mut reports = Vec::new();
    for i in 0..procs {
        let p = reports_dir.join(format!("worker-{i}"));
        let bytes = std::fs::read(&p).map_err(io("чтение отчёта", &p))?;
        reports.push(WorkerReport::decode(&p, &bytes)?);
    }
    let expected = u64::from(procs) * u64::from(iters);
    match probe::stress_verify(&run_dir, &reports, expected) {
        Ok(s) => {
            out(&format!(
                "ПРОЙДЕНО: {procs} процессов × {iters} = {} обновлений за {:.2} с \
                 ({:.1} мс на обновление); занято {} раз, чтений без блокировки {}, \
                 повторов из-за временных отказов {}",
                s.total,
                elapsed.as_secs_f64(),
                elapsed.as_secs_f64() * 1000.0 / s.total.max(1) as f64,
                s.busy,
                s.unlocked_reads,
                s.retries
            ));
            for c in &s.codes {
                out(&format!("  временные отказы участника: {c}"));
            }
            if !keep {
                let _ = std::fs::remove_dir_all(&run_dir);
                let _ = std::fs::remove_dir_all(&reports_dir);
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(e) => {
            out(&format!("НЕ ПРОЙДЕНО: {e}; каталог {}", run_dir.display()));
            Ok(ExitCode::FAILURE)
        }
    }
}

fn describe(info: &LockInfo) -> String {
    format!(
        "владелец {} на {}, с {} (unix, часы владельца), счётчик {}",
        info.owner, info.host, info.since_unix, info.counter
    )
}

fn hold(args: &[String]) -> Result<ExitCode, ProbeError> {
    let dir = path_arg(args, "--dir")?;
    let interval = Duration::from_secs(num_arg(args, "--interval-secs", Some(60))?);
    let count = num_arg(args, "--count", Some(0))?;
    let lock = dir.join(LOCK_FILE);
    let start = Instant::now();
    let mut guard = loop {
        match probe::try_acquire(&lock, &probe::current_user(), &probe::current_host())? {
            Acquire::Acquired(g) => break g,
            Acquire::Busy(info) => {
                out(&format!(
                    "занято: {}",
                    info.as_ref()
                        .map_or("lock-файл недописан".to_owned(), describe)
                ));
                thread::sleep(Duration::from_secs(1));
            }
        }
    };
    out(&format!(
        "{:>8} мс захвачено: {}",
        start.elapsed().as_millis(),
        describe(guard.info())
    ));
    let mut n = 0;
    while count == 0 || n < count {
        thread::sleep(interval);
        let c = guard.heartbeat()?;
        out(&format!(
            "{:>8} мс heartbeat {c}",
            start.elapsed().as_millis()
        ));
        n += 1;
    }
    guard.release()?;
    out(&format!("{:>8} мс снято", start.elapsed().as_millis()));
    Ok(ExitCode::SUCCESS)
}

fn watch(args: &[String]) -> Result<ExitCode, ProbeError> {
    let dir = path_arg(args, "--dir")?;
    let timeout = Duration::from_secs(num_arg(args, "--timeout-secs", Some(600))?);
    let poll = Duration::from_millis(num_arg(args, "--poll-ms", Some(1000))?);
    let do_break = args.iter().any(|a| a == "--break");
    let lock = dir.join(LOCK_FILE);
    let start = Instant::now();
    let mut detector = StaleDetector::new(timeout);
    let mut last_fp = None;
    loop {
        let (fp, info) = probe::read_lock_state(&lock)?;
        let now = Instant::now();
        let state = detector.observe(fp, now);
        if fp != last_fp {
            let what = match (fp, info) {
                (None, _) => "блокировки нет".to_owned(),
                (Some(_), None) => "lock-файл недописан".to_owned(),
                (Some(_), Some(i)) => describe(&i),
            };
            out(&format!(
                "{:>8} мс изменение: {what}",
                start.elapsed().as_millis()
            ));
            last_fp = fp;
        }
        if let (Staleness::Stale { unchanged_for }, Some(observed)) = (state, fp) {
            out(&format!(
                "{:>8} мс ЗАВИСЛА: не меняется {} с",
                start.elapsed().as_millis(),
                unchanged_for.as_secs()
            ));
            if do_break {
                let broken = probe::break_stale(&lock, &observed)?;
                out(&format!(
                    "{:>8} мс {}",
                    start.elapsed().as_millis(),
                    if broken {
                        "снята"
                    } else {
                        "не снята: владелец ожил или её сняли раньше"
                    }
                ));
                return Ok(ExitCode::SUCCESS);
            }
        }
        thread::sleep(poll);
    }
}
