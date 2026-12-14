use super::*;
use proptest::prelude::*;

/// Временный каталог, удаляется в конце теста.
struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let p = std::env::temp_dir().join(format!("rdk-storage-{tag}-{}", unique_suffix()));
        fs::create_dir_all(&p).unwrap();
        Self(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn acquired(a: Acquire) -> LockGuard {
    match a {
        Acquire::Acquired(g) => g,
        Acquire::Busy(i) => panic!("ожидался захват, занято: {i:?}"),
    }
}

#[test]
fn pointer_roundtrip_and_every_prefix_rejected() {
    let p = Pointer {
        seq: 42,
        object: ObjectId::of(b"x"),
    };
    let bytes = p.encode();
    let path = Path::new("pointer");
    assert_eq!(Pointer::decode(path, &bytes).unwrap(), p);
    for n in 0..bytes.len() {
        assert!(
            Pointer::decode(path, &bytes[..n]).is_err(),
            "недописанный файл длиной {n} принят"
        );
    }
}

#[test]
fn object_store_detects_corruption() {
    let t = TempDir::new("obj");
    let store = ObjectStore::new(&t.0);
    let id = store.put(b"hello").unwrap();
    assert_eq!(store.put(b"hello").unwrap(), id);
    assert_eq!(store.get(&id).unwrap(), b"hello");
    assert_eq!(store.list().unwrap(), vec![id]);
    fs::write(store.path(&id), b"hellO").unwrap();
    assert!(matches!(store.get(&id), Err(ProbeError::Corrupt { .. })));
}

#[test]
fn lock_is_exclusive_and_shows_owner() {
    let t = TempDir::new("lock");
    let path = t.0.join(LOCK_FILE);
    let g = acquired(try_acquire(&path, "Иванов И.И.", "PC-1").unwrap());
    match try_acquire(&path, "Петров", "PC-2").unwrap() {
        Acquire::Busy(Some(info)) => {
            assert_eq!(info.owner, "Иванов И.И.");
            assert_eq!(info.host, "PC-1");
            assert_eq!(info.counter, 0);
        }
        other => panic!("ожидалось «занято»: {other:?}"),
    }
    g.release().unwrap();
    assert!(!path.exists());
    acquired(try_acquire(&path, "Петров", "PC-2").unwrap())
        .release()
        .unwrap();
}

#[test]
fn half_written_lock_is_busy_unknown() {
    let t = TempDir::new("empty");
    let path = t.0.join(LOCK_FILE);
    fs::write(&path, b"rdk-lock v1\ntoken a\n").unwrap();
    assert!(matches!(
        try_acquire(&path, "u", "h").unwrap(),
        Acquire::Busy(None)
    ));
}

#[test]
fn heartbeat_is_visible_and_detects_loss() {
    let t = TempDir::new("hb");
    let path = t.0.join(LOCK_FILE);
    let mut g = acquired(try_acquire(&path, "u", "h").unwrap());
    assert_eq!(g.heartbeat().unwrap(), 1);
    assert_eq!(g.heartbeat().unwrap(), 2);
    let seen = LockInfo::decode(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(seen.counter, 2);
    assert_eq!(seen.token, g.info().token);

    // Блокировку сняли как зависшую и захватил другой.
    let fp = fingerprint(&path).unwrap().unwrap();
    assert!(break_stale(&path, &fp).unwrap());
    let other = acquired(try_acquire(&path, "v", "h2").unwrap());
    assert!(matches!(g.heartbeat(), Err(ProbeError::LockLost { .. })));
    drop(g);
    // Drop прежнего владельца не трогает чужую блокировку.
    assert!(path.exists());
    other.release().unwrap();
}

#[test]
fn stale_detector_uses_observer_clock() {
    let timeout = Duration::from_secs(600);
    let mut d = StaleDetector::new(timeout);
    let t0 = Instant::now();
    let a = Some([1u8; 32]);
    let b = Some([2u8; 32]);
    assert_eq!(d.observe(None, t0), Staleness::Free);
    assert!(matches!(d.observe(a, t0), Staleness::Alive { .. }));
    assert!(matches!(
        d.observe(a, t0 + Duration::from_secs(599)),
        Staleness::Alive { .. }
    ));
    // Heartbeat (содержимое изменилось) сбрасывает отсчёт.
    assert!(matches!(
        d.observe(b, t0 + Duration::from_secs(599)),
        Staleness::Alive { .. }
    ));
    assert!(matches!(
        d.observe(b, t0 + Duration::from_secs(1000)),
        Staleness::Alive { .. }
    ));
    assert_eq!(
        d.observe(b, t0 + Duration::from_secs(1199)),
        Staleness::Stale {
            unchanged_for: timeout
        }
    );
    // Блокировку сняли — свободно, затем новая — отсчёт заново.
    assert_eq!(
        d.observe(None, t0 + Duration::from_secs(1200)),
        Staleness::Free
    );
    assert!(matches!(
        d.observe(b, t0 + Duration::from_secs(1201)),
        Staleness::Alive { .. }
    ));
}

#[test]
fn break_stale_respects_late_heartbeat_and_single_winner() {
    let t = TempDir::new("break");
    let path = t.0.join(LOCK_FILE);
    let mut g = acquired(try_acquire(&path, "u", "h").unwrap());
    let observed = fingerprint(&path).unwrap().unwrap();
    // Владелец ожил после наблюдения — снимать нельзя, файл возвращается.
    g.heartbeat().unwrap();
    assert!(!break_stale(&path, &observed).unwrap());
    assert_eq!(
        LockInfo::decode(&fs::read(&path).unwrap()).unwrap().counter,
        1
    );
    // Теперь отпечаток актуален: снимает только первый.
    let observed = fingerprint(&path).unwrap().unwrap();
    assert!(break_stale(&path, &observed).unwrap());
    assert!(!break_stale(&path, &observed).unwrap());
    assert!(matches!(g.release(), Err(ProbeError::LockLost { .. })));
    assert!(leftover_files(&t.0).unwrap().is_empty());
}

fn threads_stress(workers: u32, iters: u32) {
    let t = TempDir::new("stress");
    let dir = t.0.clone();
    let handles: Vec<_> = (0..workers)
        .map(|w| {
            let dir = dir.clone();
            thread::spawn(move || stress_worker(&dir, w, iters))
        })
        .collect();
    let reports: Vec<WorkerReport> = handles
        .into_iter()
        .map(|h| h.join().unwrap().unwrap())
        .collect();
    let s = stress_verify(&dir, &reports, u64::from(workers * iters)).unwrap();
    assert_eq!(s.total, u64::from(workers * iters));
}

#[test]
fn stress_threads_2() {
    threads_stress(2, 40);
}

#[test]
fn stress_threads_8() {
    threads_stress(8, 15);
}

#[test]
fn put_back_keeps_new_owner() {
    // Владелец ожил, но место уже занял новый: возврат не заменяет новую блокировку.
    let t = TempDir::new("putback");
    let path = t.0.join(LOCK_FILE);
    let old = acquired(try_acquire(&path, "old", "h").unwrap());
    let aside = side_name(&path, "broken");
    fs::rename(&path, &aside).unwrap();
    let new = acquired(try_acquire(&path, "new", "h").unwrap());
    put_back(&aside, &path).unwrap();
    assert!(!aside.exists());
    assert!(new.still_ours().unwrap());
    assert!(!old.still_ours().unwrap());
    // release прежнего владельца не трогает чужую блокировку.
    assert!(matches!(old.release(), Err(ProbeError::LockLost { .. })));
    assert!(new.still_ours().unwrap());
    new.release().unwrap();
    assert!(leftover_files(&t.0).unwrap().is_empty());
}

#[test]
fn acquire_in_missing_dir_is_error_not_busy() {
    let t = TempDir::new("nodir");
    let path = t.0.join("нет-такого").join(LOCK_FILE);
    assert!(try_acquire(&path, "u", "h").is_err());
}

#[test]
fn verify_catches_lost_update() {
    let t = TempDir::new("lost");
    let r = stress_worker(&t.0, 0, 3).unwrap();
    // Подложить «потерянное» обновление: участник якобы записал ещё номер 4.
    let mut fake = r.clone();
    fake.seqs.push(4);
    assert!(stress_verify(&t.0, &[fake], 4).is_err());
    // Повтор номера — два владельца.
    let mut dup = r.clone();
    dup.seqs[2] = 2;
    assert!(stress_verify(&t.0, &[dup], 3).is_err());
    assert!(stress_verify(&t.0, &[r], 3).is_ok());
}

#[test]
fn worker_report_roundtrip() {
    let r = WorkerReport {
        seqs: vec![1, 5, 9],
        busy: 3,
        unlocked_reads: 2,
        retries: 0,
        codes: "PermissionDenied/5:2".to_owned(),
    };
    assert_eq!(
        WorkerReport::decode(Path::new("r"), &r.encode()).unwrap(),
        r
    );
}

proptest! {
    #[test]
    fn pointer_any_roundtrip_and_truncation(seq in any::<u64>(), data in proptest::collection::vec(any::<u8>(), 0..64), cut in 0usize..200) {
        let p = Pointer { seq, object: ObjectId::of(&data) };
        let bytes = p.encode();
        let path = Path::new("p");
        prop_assert_eq!(Pointer::decode(path, &bytes).unwrap(), p);
        let cut = cut % bytes.len();
        prop_assert!(Pointer::decode(path, &bytes[..cut]).is_err());
    }

    #[test]
    fn lock_info_any_text(owner in "\\PC{0,30}", host in "\\PC{0,20}") {
        let i = LockInfo { token: "t".into(), owner: owner.clone(), host: host.clone(), since_unix: 1, counter: 7 };
        let d = LockInfo::decode(&i.encode()).unwrap();
        prop_assert_eq!(d.owner, clean(&owner));
        prop_assert_eq!(d.host, clean(&host));
        prop_assert_eq!(d.counter, 7);
    }
}
