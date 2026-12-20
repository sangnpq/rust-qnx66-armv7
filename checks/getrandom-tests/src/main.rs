//! Runtime tests for the `getrandom` crate (0.2, 0.3, 0.4) and `rand` 0.9 on BB10.3.3.
//!
//! On `target_os = "nto"` every getrandom line uses its `use_file` backend: it opens
//! `/dev/urandom` once (O_CLOEXEC), keeps the fd, and `read`s from it. No getrandom patch
//! is needed; the crates only need the patched `libc` (see `.cargo/config.toml`).
//!
//! Each test runs in its own child process (`--run <name>`) because the target uses
//! `panic = abort`, and because the `*_first_call_race` tests must be the first getrandom
//! call of their process. Usage: `getrandom-tests [filter] | --list | --run <name>`.

use std::collections::HashSet;
use std::mem::MaybeUninit;
use std::process::Command;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

type TestFn = fn();

const TESTS: &[(&str, TestFn)] = &[
    ("v02_fill_sizes", v02_fill_sizes),
    ("v03_fill_sizes", v03_fill_sizes),
    ("v04_fill_sizes", v04_fill_sizes),
    ("v03_fill_uninit_u32_u64", v03_fill_uninit_u32_u64),
    ("v04_fill_uninit_u32_u64", v04_fill_uninit_u32_u64),
    ("v02_first_call_race", v02_first_call_race),
    ("v03_first_call_race", v03_first_call_race),
    ("v04_first_call_race", v04_first_call_race),
    ("distribution_1mib", distribution_1mib),
    ("no_repeats", no_repeats),
    ("fd_reused_cloexec", fd_reused_cloexec),
    ("throughput", throughput),
    ("rand_thread_rng", rand_thread_rng),
    ("rand_std_rng_from_os", rand_std_rng_from_os),
    ("rand_os_rng", rand_os_rng),
];

const SIZES: &[usize] = &[0, 1, 7, 16, 32, 255, 4096, 65536, 1 << 20];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--run") => {
            let name = args.get(2).expect("--run needs a test name");
            let (_, f) = TESTS.iter().find(|(n, _)| n == name).expect("unknown test");
            f();
        }
        Some("--list") => TESTS.iter().for_each(|(n, _)| println!("{n}")),
        filter => run_all(filter),
    }
}

fn run_all(filter: Option<&str>) {
    let exe = std::env::current_exe().expect("current_exe");
    let (mut pass, mut fail) = (0, 0);
    for (name, _) in TESTS {
        if filter.is_some_and(|f| !name.contains(f)) {
            continue;
        }
        let start = Instant::now();
        let out = Command::new(&exe).args(["--run", name]).output().expect("spawn test");
        let ms = start.elapsed().as_millis();
        let ok = out.status.success();
        if ok { pass += 1 } else { fail += 1 }
        println!("{} {name} ({ms} ms)", if ok { "PASS" } else { "FAIL" });
        let text = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
        if !ok {
            println!("    {}", out.status);
        }
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            println!("    {line}");
        }
    }
    println!("getrandom-tests: {pass} passed, {fail} failed");
    std::process::exit(if fail == 0 { 0 } else { 1 });
}

/// Every buffer of 16+ bytes must not be all zero and two fills must differ.
fn check_fill(name: &str, fill: impl Fn(&mut [u8])) {
    for &n in SIZES {
        let mut a = vec![0u8; n];
        let mut b = vec![0u8; n];
        fill(&mut a);
        fill(&mut b);
        if n >= 16 {
            assert!(a.iter().any(|&x| x != 0), "{name}: {n} bytes all zero");
            assert_ne!(a, b, "{name}: two {n}-byte fills are equal");
        }
    }
}

fn v02_fill_sizes() {
    check_fill("0.2", |b| getrandom02::getrandom(b).unwrap());
}

fn v03_fill_sizes() {
    check_fill("0.3", |b| getrandom03::fill(b).unwrap());
}

fn v04_fill_sizes() {
    check_fill("0.4", |b| getrandom04::fill(b).unwrap());
}

fn v03_fill_uninit_u32_u64() {
    let mut buf = [MaybeUninit::<u8>::uninit(); 64];
    let got = getrandom03::fill_uninit(&mut buf).unwrap();
    assert_eq!(got.len(), 64);
    assert!(got.iter().any(|&x| x != 0));
    let a: HashSet<u64> = (0..64).map(|_| getrandom03::u64().unwrap()).collect();
    assert_eq!(a.len(), 64, "u64 repeated");
    let b: HashSet<u32> = (0..64).map(|_| getrandom03::u32().unwrap()).collect();
    assert!(b.len() >= 63, "u32 repeated too often");
}

fn v04_fill_uninit_u32_u64() {
    let mut buf = [MaybeUninit::<u8>::uninit(); 64];
    let got = getrandom04::fill_uninit(&mut buf).unwrap();
    assert_eq!(got.len(), 64);
    assert!(got.iter().any(|&x| x != 0));
    let a: HashSet<u64> = (0..64).map(|_| getrandom04::u64().unwrap()).collect();
    assert_eq!(a.len(), 64, "u64 repeated");
    let b: HashSet<u32> = (0..64).map(|_| getrandom04::u32().unwrap()).collect();
    assert!(b.len() >= 63, "u32 repeated too often");
}

/// 16 threads make the first call of the process at the same moment. This drives
/// `use_file`'s one-time open: one thread opens `/dev/urandom`, the others wait
/// (nanosleep loop on nto) and must then read through the same fd.
fn first_call_race(fill: fn(&mut [u8])) {
    const N: usize = 16;
    let barrier = Arc::new(Barrier::new(N));
    let hs: Vec<_> = (0..N)
        .map(|_| {
            let b = barrier.clone();
            thread::spawn(move || {
                b.wait();
                let mut buf = [0u8; 32];
                fill(&mut buf);
                buf
            })
        })
        .collect();
    let bufs: HashSet<[u8; 32]> = hs.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(bufs.len(), N, "threads got identical output");
    assert!(bufs.iter().all(|b| b.iter().any(|&x| x != 0)));
}

fn v02_first_call_race() {
    first_call_race(|b| getrandom02::getrandom(b).unwrap());
}

fn v03_first_call_race() {
    first_call_race(|b| getrandom03::fill(b).unwrap());
}

fn v04_first_call_race() {
    first_call_race(|b| getrandom04::fill(b).unwrap());
}

/// Loose sanity bounds, not a randomness test suite: 1 MiB, byte counts near 4096,
/// set-bit ratio near 50 %.
fn distribution_1mib() {
    let mut buf = vec![0u8; 1 << 20];
    getrandom03::fill(&mut buf).unwrap();
    let mut counts = [0u32; 256];
    buf.iter().for_each(|&b| counts[b as usize] += 1);
    let (min, max) = (counts.iter().min().unwrap(), counts.iter().max().unwrap());
    println!("byte counts: min {min} max {max} (expect ~4096)");
    assert!(*min > 3500 && *max < 4700, "byte histogram out of range");
    let ones: u64 = buf.iter().map(|b| b.count_ones() as u64).sum();
    let ratio = ones as f64 / (buf.len() as f64 * 8.0);
    println!("set-bit ratio: {ratio:.5}");
    assert!((0.499..0.501).contains(&ratio), "bit ratio {ratio}");
}

/// 10 000 16-byte values across all three lines must all be distinct.
fn no_repeats() {
    let mut seen = HashSet::new();
    for i in 0..10_000 {
        let mut b = [0u8; 16];
        match i % 3 {
            0 => getrandom02::getrandom(&mut b).unwrap(),
            1 => getrandom03::fill(&mut b).unwrap(),
            _ => getrandom04::fill(&mut b).unwrap(),
        }
        assert!(seen.insert(b), "repeat after {i} values");
    }
}

unsafe extern "C" {
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
}

fn open_fds() -> Vec<i32> {
    (0..256).filter(|&fd| unsafe { fcntl(fd, 1 /* F_GETFD */) } >= 0).collect()
}

/// Each getrandom line opens `/dev/urandom` once and keeps it; repeated calls must not
/// leak fds, and the kept fd must be close-on-exec.
fn fd_reused_cloexec() {
    let before = open_fds();
    for _ in 0..200 {
        let mut b = [0u8; 8];
        getrandom02::getrandom(&mut b).unwrap();
        getrandom03::fill(&mut b).unwrap();
        getrandom04::fill(&mut b).unwrap();
    }
    let after = open_fds();
    let new: Vec<i32> = after.iter().copied().filter(|fd| !before.contains(fd)).collect();
    println!("fds before {before:?}, new after 600 calls {new:?}");
    assert!(new.len() <= 3, "fd leak: {new:?}");
    for fd in new {
        let flags = unsafe { fcntl(fd, 1 /* F_GETFD */) };
        assert!(flags & 1 /* FD_CLOEXEC */ != 0, "fd {fd} lacks FD_CLOEXEC");
    }
}

fn throughput() {
    let mut buf = vec![0u8; 4 << 20];
    let start = Instant::now();
    getrandom03::fill(&mut buf).unwrap();
    let e = start.elapsed();
    let mibs = 4.0 / e.as_secs_f64();
    println!("4 MiB in {e:?} ({mibs:.1} MiB/s)");
    assert!(e < Duration::from_secs(20), "too slow: {e:?}");
}

fn rand_thread_rng() {
    use rand::seq::SliceRandom;
    use rand::Rng;
    let mut rng = rand::rng();
    let xs: HashSet<u64> = (0..1000).map(|_| rng.random()).collect();
    assert_eq!(xs.len(), 1000);
    for _ in 0..10_000 {
        let v = rng.random_range(10..20);
        assert!((10..20).contains(&v));
    }
    let mut v: Vec<u32> = (0..100).collect();
    v.shuffle(&mut rng);
    assert_ne!(v, (0..100).collect::<Vec<_>>());
    let mut sorted = v.clone();
    sorted.sort();
    assert_eq!(sorted, (0..100).collect::<Vec<_>>());
    let f: f64 = rng.random();
    assert!((0.0..1.0).contains(&f));
}

fn rand_std_rng_from_os() {
    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};
    let mut a = StdRng::from_os_rng();
    let mut b = StdRng::from_os_rng();
    let (x, y): (u64, u64) = (a.random(), b.random());
    assert_ne!(x, y, "two OS-seeded StdRng gave the same first value");
    // Seeded generators stay deterministic.
    let mut c = StdRng::seed_from_u64(7);
    let mut d = StdRng::seed_from_u64(7);
    assert_eq!(c.random::<u64>(), d.random::<u64>());
}

fn rand_os_rng() {
    use rand::rngs::OsRng;
    use rand::TryRngCore;
    let mut r = OsRng;
    let a = r.try_next_u64().unwrap();
    let b = r.try_next_u64().unwrap();
    assert_ne!(a, b);
    let mut buf = [0u8; 64];
    r.try_fill_bytes(&mut buf).unwrap();
    assert!(buf.iter().any(|&x| x != 0));
}
