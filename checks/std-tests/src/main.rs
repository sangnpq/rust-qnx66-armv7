//! Runtime tests for Rust `std` on BB10.3.3 (Q10): threads, sync, TCP, UDP, Unix sockets,
//! DNS and processes.
//!
//! The target uses `panic = abort`, so the runner starts each test in its own child process
//! (`std-tests --run <name>`): a failing test aborts only that child.
//!
//! Usage on the device:
//!   std-tests            run every test, print PASS / FAIL / SKIP lines and a summary
//!   std-tests <filter>   run tests whose name contains <filter>
//!   std-tests --inline   run every test in this process (stops at the first panic)
//!   std-tests --list     list test names
//!
//! Exit code: 0 when no test failed, 1 otherwise. A child exits 77 to report SKIP.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{
    IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs,
    UdpSocket,
};
use std::os::unix::net::{UnixDatagram, UnixListener, UnixStream};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Barrier, Condvar, LazyLock, Mutex, OnceLock, RwLock};
use std::thread;
use std::time::{Duration, Instant};

/// A test returns `Ok(())`, `Err(Skip(..))` when the device lacks a feature, or panics.
enum Outcome {
    Skip(String),
}
type TestResult = Result<(), Outcome>;
type TestFn = fn() -> TestResult;

const SKIP_EXIT: i32 = 77;
const TEST_TIMEOUT: Duration = Duration::from_secs(30);

const TESTS: &[(&str, TestFn)] = &[
    // threads and sync
    ("thread_spawn_join", thread_spawn_join),
    ("thread_builder_name", thread_builder_name),
    ("thread_stack_size", thread_stack_size),
    ("thread_scoped", thread_scoped),
    ("thread_local_dtor", thread_local_dtor),
    ("thread_park_unpark", thread_park_unpark),
    ("thread_sleep_instant", thread_sleep_instant),
    ("thread_available_parallelism", thread_available_parallelism),
    ("thread_many", thread_many),
    ("sync_mutex_counter", sync_mutex_counter),
    ("sync_rwlock", sync_rwlock),
    ("sync_condvar", sync_condvar),
    ("sync_condvar_timeout", sync_condvar_timeout),
    ("sync_barrier", sync_barrier),
    ("sync_mpsc", sync_mpsc),
    ("sync_sync_channel", sync_sync_channel),
    ("sync_atomic_u64", sync_atomic_u64),
    ("sync_once_lazy", sync_once_lazy),
    // TCP
    ("tcp_echo_64k", tcp_echo_64k),
    ("tcp_many_clients", tcp_many_clients),
    ("tcp_addrs", tcp_addrs),
    ("tcp_shutdown_eof", tcp_shutdown_eof),
    ("tcp_try_clone", tcp_try_clone),
    ("tcp_options", tcp_options),
    ("tcp_read_timeout", tcp_read_timeout),
    ("tcp_nonblocking", tcp_nonblocking),
    ("tcp_peek", tcp_peek),
    ("tcp_connect_refused", tcp_connect_refused),
    ("tcp_connect_timeout", tcp_connect_timeout),
    ("tcp_ipv6_loopback", tcp_ipv6_loopback),
    // UDP
    ("udp_send_recv", udp_send_recv),
    ("udp_connected", udp_connected),
    ("udp_options", udp_options),
    ("udp_read_timeout", udp_read_timeout),
    // name resolution
    ("dns_numeric", dns_numeric),
    ("dns_localhost", dns_localhost),
    // Unix domain sockets
    ("unix_stream", unix_stream),
    ("unix_stream_pair", unix_stream_pair),
    ("unix_datagram", unix_datagram),
    // processes
    ("process_output", process_output),
    ("process_stdin_pipe", process_stdin_pipe),
    ("process_exit_status", process_exit_status),
    ("process_current_exe", process_current_exe),
];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--run") => run_one(args.get(2).expect("--run needs a test name")),
        Some("--list") => TESTS.iter().for_each(|(name, _)| println!("{name}")),
        Some("--inline") => run_all(None, true),
        filter => run_all(filter, false),
    }
}

/// Child process: run one test, exit 0 / 77 (skip) / abort on panic.
fn run_one(name: &str) -> ! {
    let (_, test) = TESTS.iter().find(|(n, _)| *n == name).expect("unknown test");
    match test() {
        Ok(()) => std::process::exit(0),
        Err(Outcome::Skip(why)) => {
            println!("{why}");
            std::process::exit(SKIP_EXIT)
        }
    }
}

fn run_all(filter: Option<&str>, inline: bool) {
    let exe = std::env::current_exe().expect("current_exe");
    let (mut pass, mut fail, mut skip) = (0, 0, 0);
    let mut failed = Vec::new();

    for (name, test) in TESTS {
        if filter.is_some_and(|f| !name.contains(f)) {
            continue;
        }
        let start = Instant::now();
        let (status, detail) = if inline {
            match test() {
                Ok(()) => ("PASS", String::new()),
                Err(Outcome::Skip(why)) => ("SKIP", why),
            }
        } else {
            run_child(&exe, name)
        };
        let ms = start.elapsed().as_millis();
        match status {
            "PASS" => pass += 1,
            "SKIP" => skip += 1,
            _ => {
                fail += 1;
                failed.push(*name);
            }
        }
        println!("{status} {name} ({ms} ms)");
        for line in detail.lines().filter(|l| !l.trim().is_empty()) {
            println!("    {line}");
        }
    }

    println!("std-tests: {pass} passed, {fail} failed, {skip} skipped");
    if !failed.is_empty() {
        println!("failed: {}", failed.join(" "));
        std::process::exit(1);
    }
}

/// Run `exe --run name` with a timeout; return status and combined output.
fn run_child(exe: &std::path::Path, name: &str) -> (&'static str, String) {
    let mut child = match Command::new(exe)
        .args(["--run", name])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return ("FAIL", format!("spawn failed: {e}")),
    };

    // Drain pipes on threads so a chatty test cannot block on a full pipe.
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let out_t = thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let err_t = thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });

    let deadline = Instant::now() + TEST_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => thread::sleep(Duration::from_millis(20)),
            Err(e) => return ("FAIL", format!("wait failed: {e}")),
        }
    };
    let output = out_t.join().unwrap() + &err_t.join().unwrap();

    match status {
        None => ("FAIL", format!("timed out after {TEST_TIMEOUT:?}\n{output}")),
        Some(st) if st.success() => ("PASS", output),
        Some(st) if st.code() == Some(SKIP_EXIT) => ("SKIP", output),
        Some(st) => ("FAIL", format!("{st}\n{output}")),
    }
}

fn skip<T>(why: impl Into<String>) -> Result<T, Outcome> {
    Err(Outcome::Skip(why.into()))
}

fn loopback_listener() -> TcpListener {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind 127.0.0.1:0")
}

fn tmp_path(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("std-tests-{}-{tag}", std::process::id()))
}

// ---------------------------------------------------------------- threads and sync

fn thread_spawn_join() -> TestResult {
    let handles: Vec<_> = (0..8u64).map(|i| thread::spawn(move || i * i)).collect();
    let sum: u64 = handles.into_iter().map(|h| h.join().unwrap()).sum();
    assert_eq!(sum, (0..8u64).map(|i| i * i).sum());
    Ok(())
}

fn thread_builder_name() -> TestResult {
    let name = thread::Builder::new()
        .name("bb10-worker".into())
        .spawn(|| thread::current().name().map(str::to_owned))
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(name.as_deref(), Some("bb10-worker"));
    assert_eq!(thread::current().name(), Some("main"));
    Ok(())
}

fn thread_stack_size() -> TestResult {
    // Touch most of a 512 KiB stack to prove the requested size was honoured.
    let r = thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(|| {
            let buf = [7u8; 384 * 1024];
            std::hint::black_box(&buf).iter().map(|&b| b as u64).sum::<u64>()
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(r, 7 * 384 * 1024);
    Ok(())
}

fn thread_scoped() -> TestResult {
    let mut data = vec![1u32; 1000];
    thread::scope(|s| {
        for chunk in data.chunks_mut(100) {
            s.spawn(move || chunk.iter_mut().for_each(|x| *x *= 3));
        }
    });
    assert!(data.iter().all(|&x| x == 3));
    Ok(())
}

static TLS_DROPS: AtomicUsize = AtomicUsize::new(0);

struct DropCounter;
impl Drop for DropCounter {
    fn drop(&mut self) {
        TLS_DROPS.fetch_add(1, Ordering::SeqCst);
    }
}

thread_local! {
    static TLS_VALUE: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static TLS_DROP: std::cell::RefCell<Option<DropCounter>> = const { std::cell::RefCell::new(None) };
}

fn thread_local_dtor() -> TestResult {
    // BB10 has no ELF TLS: thread_local! goes through pthread_key_*. Values must be
    // per-thread and destructors must run at thread exit.
    TLS_VALUE.with(|v| v.set(1));
    let handles: Vec<_> = (2..6u32)
        .map(|i| {
            thread::spawn(move || {
                TLS_VALUE.with(|v| {
                    assert_eq!(v.get(), 0);
                    v.set(i);
                });
                TLS_DROP.with(|d| *d.borrow_mut() = Some(DropCounter));
                thread::sleep(Duration::from_millis(10));
                TLS_VALUE.with(|v| v.get())
            })
        })
        .collect();
    let got: Vec<u32> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    assert_eq!(got, vec![2, 3, 4, 5]);
    assert_eq!(TLS_VALUE.with(|v| v.get()), 1);
    assert_eq!(TLS_DROPS.load(Ordering::SeqCst), 4, "TLS destructors did not run");
    Ok(())
}

fn thread_park_unpark() -> TestResult {
    let flag = Arc::new(AtomicUsize::new(0));
    let f2 = flag.clone();
    let t = thread::spawn(move || {
        while f2.load(Ordering::SeqCst) == 0 {
            thread::park();
        }
    });
    thread::sleep(Duration::from_millis(20));
    flag.store(1, Ordering::SeqCst);
    t.thread().unpark();
    t.join().unwrap();

    let start = Instant::now();
    thread::park_timeout(Duration::from_millis(50));
    assert!(start.elapsed() < Duration::from_secs(5));
    Ok(())
}

fn thread_sleep_instant() -> TestResult {
    let start = Instant::now();
    thread::sleep(Duration::from_millis(100));
    let e = start.elapsed();
    assert!(e >= Duration::from_millis(100), "slept only {e:?}");
    assert!(e < Duration::from_secs(2), "slept {e:?}");
    let now = std::time::SystemTime::now();
    let secs = now.duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    assert!(secs > 1_600_000_000, "system clock looks wrong: {secs}");
    Ok(())
}

fn thread_available_parallelism() -> TestResult {
    // Uses `_syspage_ptr->num_cpu` on nto.
    let n = thread::available_parallelism().unwrap().get();
    println!("available_parallelism = {n}");
    assert!((1..=64).contains(&n));
    Ok(())
}

fn thread_many() -> TestResult {
    // 64 short-lived threads, 4 rounds.
    for _ in 0..4 {
        let hs: Vec<_> = (0..64).map(|i| thread::spawn(move || i)).collect();
        let s: usize = hs.into_iter().map(|h| h.join().unwrap()).sum();
        assert_eq!(s, (0..64).sum());
    }
    Ok(())
}

fn sync_mutex_counter() -> TestResult {
    let c = Arc::new(Mutex::new(0u64));
    let hs: Vec<_> = (0..8)
        .map(|_| {
            let c = c.clone();
            thread::spawn(move || {
                for _ in 0..10_000 {
                    *c.lock().unwrap() += 1;
                }
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert_eq!(*c.lock().unwrap(), 80_000);
    assert!(c.try_lock().is_ok());
    Ok(())
}

fn sync_rwlock() -> TestResult {
    let l = Arc::new(RwLock::new(vec![0u32; 16]));
    let readers: Vec<_> = (0..4)
        .map(|_| {
            let l = l.clone();
            thread::spawn(move || {
                for _ in 0..1000 {
                    let v = l.read().unwrap();
                    let first = v[0];
                    assert!(v.iter().all(|&x| x == first), "torn write observed");
                }
            })
        })
        .collect();
    let writer = {
        let l = l.clone();
        thread::spawn(move || {
            for i in 1..=500 {
                l.write().unwrap().iter_mut().for_each(|x| *x = i);
            }
        })
    };
    writer.join().unwrap();
    readers.into_iter().for_each(|h| h.join().unwrap());
    assert!(l.read().unwrap().iter().all(|&x| x == 500));
    Ok(())
}

fn sync_condvar() -> TestResult {
    let pair = Arc::new((Mutex::new(0u32), Condvar::new()));
    let p2 = pair.clone();
    let producer = thread::spawn(move || {
        for i in 1..=100 {
            let (m, cv) = &*p2;
            *m.lock().unwrap() = i;
            cv.notify_all();
            thread::yield_now();
        }
    });
    let (m, cv) = &*pair;
    let g = cv.wait_while(m.lock().unwrap(), |v| *v < 100).unwrap();
    assert_eq!(*g, 100);
    drop(g);
    producer.join().unwrap();
    Ok(())
}

fn sync_condvar_timeout() -> TestResult {
    // Exercises pthread_cond_timedwait and TIMESPEC_MAX_CAPPED handling.
    let m = Mutex::new(());
    let cv = Condvar::new();
    let start = Instant::now();
    let (_g, r) = cv.wait_timeout(m.lock().unwrap(), Duration::from_millis(100)).unwrap();
    let e = start.elapsed();
    assert!(r.timed_out());
    assert!(e >= Duration::from_millis(90), "woke after {e:?}");
    assert!(e < Duration::from_secs(3), "woke after {e:?}");

    // A huge timeout must not overflow; notify from another thread ends the wait.
    let pair = Arc::new((Mutex::new(false), Condvar::new()));
    let p2 = pair.clone();
    let t = thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        *p2.0.lock().unwrap() = true;
        p2.1.notify_one();
    });
    let (m, cv) = &*pair;
    let (g, r) = cv.wait_timeout_while(m.lock().unwrap(), Duration::MAX, |v| !*v).unwrap();
    assert!(*g && !r.timed_out());
    drop(g);
    t.join().unwrap();
    Ok(())
}

fn sync_barrier() -> TestResult {
    let b = Arc::new(Barrier::new(6));
    let leaders = Arc::new(AtomicUsize::new(0));
    let hs: Vec<_> = (0..6)
        .map(|_| {
            let (b, l) = (b.clone(), leaders.clone());
            thread::spawn(move || {
                if b.wait().is_leader() {
                    l.fetch_add(1, Ordering::SeqCst);
                }
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert_eq!(leaders.load(Ordering::SeqCst), 1);
    Ok(())
}

fn sync_mpsc() -> TestResult {
    let (tx, rx) = mpsc::channel::<u32>();
    for p in 0..4 {
        let tx = tx.clone();
        thread::spawn(move || (0..250).for_each(|i| tx.send(p * 1000 + i).unwrap()));
    }
    drop(tx);
    let mut got: Vec<u32> = rx.iter().collect();
    got.sort();
    let mut want: Vec<u32> = (0..4).flat_map(|p| (0..250).map(move |i| p * 1000 + i)).collect();
    want.sort();
    assert_eq!(got, want);

    let (_tx, rx) = mpsc::channel::<u32>();
    assert_eq!(rx.recv_timeout(Duration::from_millis(50)), Err(mpsc::RecvTimeoutError::Timeout));
    Ok(())
}

fn sync_sync_channel() -> TestResult {
    let (tx, rx) = mpsc::sync_channel::<usize>(2);
    let t = thread::spawn(move || (0..100).for_each(|i| tx.send(i).unwrap()));
    let got: Vec<usize> = rx.iter().collect();
    t.join().unwrap();
    assert_eq!(got, (0..100).collect::<Vec<_>>());
    Ok(())
}

fn sync_atomic_u64() -> TestResult {
    // max-atomic-width = 64: AtomicU64 uses ldrexd/strexd on ARMv7.
    let a = Arc::new(AtomicU64::new(u64::MAX - 1_000_000));
    let hs: Vec<_> = (0..4)
        .map(|_| {
            let a = a.clone();
            thread::spawn(move || {
                for _ in 0..50_000 {
                    a.fetch_add(1, Ordering::Relaxed);
                }
            })
        })
        .collect();
    hs.into_iter().for_each(|h| h.join().unwrap());
    assert_eq!(a.load(Ordering::SeqCst), u64::MAX - 1_000_000 + 200_000);
    assert_eq!(
        a.compare_exchange(u64::MAX - 800_000, 1 << 40, Ordering::SeqCst, Ordering::SeqCst),
        Ok(u64::MAX - 800_000)
    );
    assert_eq!(a.load(Ordering::SeqCst), 1 << 40);
    Ok(())
}

static ONCE: OnceLock<u64> = OnceLock::new();
static LAZY_INITS: AtomicUsize = AtomicUsize::new(0);
static LAZY: LazyLock<u64> = LazyLock::new(|| {
    LAZY_INITS.fetch_add(1, Ordering::SeqCst);
    thread::sleep(Duration::from_millis(20));
    42
});

fn sync_once_lazy() -> TestResult {
    let hs: Vec<_> = (0..8u64)
        .map(|i| thread::spawn(move || (*ONCE.get_or_init(|| i + 100), *LAZY)))
        .collect();
    let rs: Vec<_> = hs.into_iter().map(|h| h.join().unwrap()).collect();
    let first = rs[0].0;
    assert!(rs.iter().all(|&(o, l)| o == first && l == 42));
    assert_eq!(LAZY_INITS.load(Ordering::SeqCst), 1);
    Ok(())
}

// ---------------------------------------------------------------- TCP

fn tcp_echo_64k() -> TestResult {
    let l = loopback_listener();
    let addr = l.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut buf = [0u8; 4096];
        loop {
            let n = s.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            s.write_all(&buf[..n]).unwrap();
        }
    });

    let data: Vec<u8> = (0..65536u32).map(|i| (i * 31 % 251) as u8).collect();
    let mut c = TcpStream::connect(addr).unwrap();
    let mut rc = c.try_clone().unwrap();
    let reader = thread::spawn(move || {
        let mut got = Vec::new();
        rc.read_to_end(&mut got).unwrap();
        got
    });
    c.write_all(&data).unwrap();
    c.shutdown(Shutdown::Write).unwrap();
    let got = reader.join().unwrap();
    server.join().unwrap();
    assert_eq!(got.len(), data.len());
    assert!(got == data, "echoed bytes differ");
    Ok(())
}

fn tcp_many_clients() -> TestResult {
    let l = loopback_listener();
    let addr = l.local_addr().unwrap();
    const N: usize = 16;
    let server = thread::spawn(move || {
        let mut workers = Vec::new();
        for _ in 0..N {
            let (mut s, _) = l.accept().unwrap();
            workers.push(thread::spawn(move || {
                let mut b = [0u8; 8];
                s.read_exact(&mut b).unwrap();
                let v = u64::from_le_bytes(b) * 2;
                s.write_all(&v.to_le_bytes()).unwrap();
            }));
        }
        workers.into_iter().for_each(|w| w.join().unwrap());
    });
    let clients: Vec<_> = (0..N as u64)
        .map(|i| {
            thread::spawn(move || {
                let mut c = TcpStream::connect(addr).unwrap();
                c.write_all(&i.to_le_bytes()).unwrap();
                let mut b = [0u8; 8];
                c.read_exact(&mut b).unwrap();
                assert_eq!(u64::from_le_bytes(b), i * 2);
            })
        })
        .collect();
    clients.into_iter().for_each(|c| c.join().unwrap());
    server.join().unwrap();
    Ok(())
}

fn tcp_addrs() -> TestResult {
    let l = loopback_listener();
    let addr = l.local_addr().unwrap();
    assert_eq!(addr.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
    assert_ne!(addr.port(), 0);
    let c = TcpStream::connect(addr).unwrap();
    let (s, peer) = l.accept().unwrap();
    assert_eq!(c.peer_addr().unwrap(), addr);
    assert_eq!(s.local_addr().unwrap(), addr);
    assert_eq!(peer, c.local_addr().unwrap());
    assert_eq!(s.peer_addr().unwrap(), c.local_addr().unwrap());
    Ok(())
}

fn tcp_shutdown_eof() -> TestResult {
    let l = loopback_listener();
    let mut c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let (mut s, _) = l.accept().unwrap();
    c.write_all(b"bye").unwrap();
    c.shutdown(Shutdown::Write).unwrap();
    let mut got = Vec::new();
    s.read_to_end(&mut got).unwrap();
    assert_eq!(got, b"bye");
    s.write_all(b"ok").unwrap();
    drop(s);
    let mut back = Vec::new();
    c.read_to_end(&mut back).unwrap();
    assert_eq!(back, b"ok");
    Ok(())
}

fn tcp_try_clone() -> TestResult {
    // try_clone uses F_DUPFD + FD_CLOEXEC on BB10 (no F_DUPFD_CLOEXEC).
    let l = loopback_listener();
    let c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let (mut s, _) = l.accept().unwrap();
    let mut c2 = c.try_clone().unwrap();
    let l2 = l.try_clone().unwrap();
    assert_eq!(l2.local_addr().unwrap(), l.local_addr().unwrap());
    drop(c);
    c2.write_all(b"clone").unwrap();
    let mut b = [0u8; 5];
    s.read_exact(&mut b).unwrap();
    assert_eq!(&b, b"clone");

    use std::os::fd::AsRawFd;
    let flags = unsafe { fcntl(c2.as_raw_fd(), 1 /* F_GETFD */) };
    assert!(flags >= 0 && flags & 1 /* FD_CLOEXEC */ != 0, "clone lacks FD_CLOEXEC: {flags}");
    Ok(())
}

unsafe extern "C" {
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
}

fn tcp_options() -> TestResult {
    let l = loopback_listener();
    let c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    c.set_nodelay(true).unwrap();
    assert!(c.nodelay().unwrap());
    c.set_nodelay(false).unwrap();
    assert!(!c.nodelay().unwrap());
    c.set_ttl(42).unwrap();
    assert_eq!(c.ttl().unwrap(), 42);
    c.set_write_timeout(Some(Duration::from_millis(1500))).unwrap();
    let wt = c.write_timeout().unwrap().unwrap();
    assert!(wt >= Duration::from_millis(1000) && wt <= Duration::from_millis(2000), "{wt:?}");
    assert!(c.take_error().unwrap().is_none());
    l.set_ttl(10).unwrap();
    assert_eq!(l.ttl().unwrap(), 10);
    Ok(())
}

fn tcp_read_timeout() -> TestResult {
    let l = loopback_listener();
    let mut c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let _s = l.accept().unwrap();
    c.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    let start = Instant::now();
    let e = c.read(&mut [0u8; 4]).unwrap_err();
    let el = start.elapsed();
    assert!(matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut), "{e:?}");
    assert!(el >= Duration::from_millis(150) && el < Duration::from_secs(5), "{el:?}");
    Ok(())
}

fn tcp_nonblocking() -> TestResult {
    let l = loopback_listener();
    l.set_nonblocking(true).unwrap();
    assert_eq!(l.accept().unwrap_err().kind(), ErrorKind::WouldBlock);

    let mut c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let mut s = loop {
        match l.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(5)),
            Err(e) => panic!("{e}"),
        }
    };
    s.set_nonblocking(true).unwrap();
    assert_eq!(s.read(&mut [0u8; 4]).unwrap_err().kind(), ErrorKind::WouldBlock);
    c.write_all(b"nb").unwrap();
    let mut b = [0u8; 2];
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match s.read(&mut b) {
            Ok(2) => break,
            Ok(n) => panic!("short read {n}"),
            Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(5))
            }
            Err(e) => panic!("{e}"),
        }
    }
    assert_eq!(&b, b"nb");
    Ok(())
}

fn tcp_peek() -> TestResult {
    let l = loopback_listener();
    let mut c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let (mut s, _) = l.accept().unwrap();
    c.write_all(b"peek").unwrap();
    let mut b = [0u8; 4];
    let n = s.peek(&mut b).unwrap();
    assert!(n > 0 && b[..n] == b"peek"[..n]);
    s.read_exact(&mut b).unwrap();
    assert_eq!(&b, b"peek");
    Ok(())
}

fn tcp_connect_refused() -> TestResult {
    let port = {
        let l = loopback_listener();
        l.local_addr().unwrap().port()
    };
    let e = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::ConnectionRefused, "{e:?}");
    Ok(())
}

fn tcp_connect_timeout() -> TestResult {
    let l = loopback_listener();
    let c = TcpStream::connect_timeout(&l.local_addr().unwrap(), Duration::from_secs(3)).unwrap();
    let _ = l.accept().unwrap();
    assert_eq!(c.peer_addr().unwrap(), l.local_addr().unwrap());
    let e = TcpStream::connect_timeout(&l.local_addr().unwrap(), Duration::ZERO).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::InvalidInput);
    Ok(())
}

fn tcp_ipv6_loopback() -> TestResult {
    let l = match TcpListener::bind((Ipv6Addr::LOCALHOST, 0)) {
        Ok(l) => l,
        Err(e) if matches!(e.kind(), ErrorKind::AddrNotAvailable | ErrorKind::Unsupported) => {
            return skip(format!("no IPv6 loopback: {e}"));
        }
        Err(e) => {
            return skip(format!("bind [::1] failed: {e} (kind {:?})", e.kind()));
        }
    };
    let addr = l.local_addr().unwrap();
    assert!(addr.is_ipv6());
    let mut c = TcpStream::connect(addr).unwrap();
    let (mut s, _) = l.accept().unwrap();
    c.write_all(b"v6").unwrap();
    let mut b = [0u8; 2];
    s.read_exact(&mut b).unwrap();
    assert_eq!(&b, b"v6");
    Ok(())
}

// ---------------------------------------------------------------- UDP

fn udp_send_recv() -> TestResult {
    let a = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let b = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    a.send_to(b"hello udp", b.local_addr().unwrap()).unwrap();
    let mut buf = [0u8; 64];
    let (n, from) = b.recv_from(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"hello udp");
    assert_eq!(from, a.local_addr().unwrap());

    a.send_to(b"peek", b.local_addr().unwrap()).unwrap();
    let (n, _) = b.peek_from(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"peek");
    let (n, _) = b.recv_from(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"peek");

    // 8 KiB datagram
    let big: Vec<u8> = (0..8192u32).map(|i| i as u8).collect();
    a.send_to(&big, b.local_addr().unwrap()).unwrap();
    let mut rb = vec![0u8; 16384];
    let (n, _) = b.recv_from(&mut rb).unwrap();
    assert_eq!(&rb[..n], &big[..]);
    Ok(())
}

fn udp_connected() -> TestResult {
    let a = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let b = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    a.connect(b.local_addr().unwrap()).unwrap();
    b.connect(a.local_addr().unwrap()).unwrap();
    assert_eq!(a.peer_addr().unwrap(), b.local_addr().unwrap());
    a.send(b"ping").unwrap();
    let mut buf = [0u8; 8];
    let n = b.recv(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"ping");
    b.send(b"pong").unwrap();
    let n = a.recv(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"pong");
    let c = a.try_clone().unwrap();
    c.send(b"clone").unwrap();
    let n = b.recv(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"clone");
    Ok(())
}

fn udp_options() -> TestResult {
    let s = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    s.set_broadcast(true).unwrap();
    assert!(s.broadcast().unwrap());
    s.set_ttl(33).unwrap();
    assert_eq!(s.ttl().unwrap(), 33);
    s.set_multicast_loop_v4(false).unwrap();
    assert!(!s.multicast_loop_v4().unwrap());
    s.set_multicast_ttl_v4(4).unwrap();
    assert_eq!(s.multicast_ttl_v4().unwrap(), 4);
    s.set_nonblocking(true).unwrap();
    assert_eq!(s.recv(&mut [0u8; 4]).unwrap_err().kind(), ErrorKind::WouldBlock);
    Ok(())
}

fn udp_read_timeout() -> TestResult {
    let s = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    s.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    let start = Instant::now();
    let e = s.recv_from(&mut [0u8; 4]).unwrap_err();
    let el = start.elapsed();
    assert!(matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut), "{e:?}");
    assert!(el >= Duration::from_millis(150) && el < Duration::from_secs(5), "{el:?}");
    Ok(())
}

// ---------------------------------------------------------------- name resolution

fn dns_numeric() -> TestResult {
    let v: Vec<SocketAddr> = "127.0.0.1:8080".to_socket_addrs().unwrap().collect();
    assert_eq!(v, vec![SocketAddr::from((Ipv4Addr::LOCALHOST, 8080))]);
    let v: Vec<SocketAddr> = ("10.1.2.3", 53).to_socket_addrs().unwrap().collect();
    assert_eq!(v, vec![SocketAddr::from(([10, 1, 2, 3], 53))]);
    Ok(())
}

fn dns_localhost() -> TestResult {
    // getaddrinfo from libsocket.so.3, resolved through /etc/hosts.
    let v: Vec<SocketAddr> = match ("localhost", 80).to_socket_addrs() {
        Ok(v) => v.collect(),
        Err(e) => return skip(format!("getaddrinfo(localhost) failed: {e}")),
    };
    println!("localhost -> {v:?}");
    assert!(!v.is_empty());
    assert!(v.iter().all(|a| a.ip().is_loopback() && a.port() == 80), "{v:?}");
    let e = "no-such-host.invalid:80".to_socket_addrs().unwrap_err();
    println!("invalid host -> {e}");
    Ok(())
}

// ---------------------------------------------------------------- Unix domain sockets

fn unix_stream() -> TestResult {
    let path = tmp_path("stream.sock");
    let _ = std::fs::remove_file(&path);
    let l = UnixListener::bind(&path).unwrap();
    let p2 = path.clone();
    let client = thread::spawn(move || {
        let mut c = UnixStream::connect(&p2).unwrap();
        c.write_all(b"unix hello").unwrap();
        c.shutdown(Shutdown::Write).unwrap();
        let mut back = String::new();
        c.read_to_string(&mut back).unwrap();
        back
    });
    let (mut s, _) = l.accept().unwrap();
    let mut got = String::new();
    s.read_to_string(&mut got).unwrap();
    assert_eq!(got, "unix hello");
    s.write_all(got.to_uppercase().as_bytes()).unwrap();
    drop(s);
    assert_eq!(client.join().unwrap(), "UNIX HELLO");
    let la = l.local_addr().unwrap();
    assert_eq!(la.as_pathname(), Some(path.as_path()));
    std::fs::remove_file(&path).unwrap();
    Ok(())
}

fn unix_stream_pair() -> TestResult {
    // socketpair(AF_UNIX) with CLOEXEC set separately on BB10.
    let (mut a, mut b) = UnixStream::pair().unwrap();
    a.write_all(b"pair").unwrap();
    let mut buf = [0u8; 4];
    b.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"pair");
    b.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
    let e = b.read(&mut buf).unwrap_err();
    assert!(matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut), "{e:?}");
    Ok(())
}

fn unix_datagram() -> TestResult {
    let pa = tmp_path("dgram-a.sock");
    let pb = tmp_path("dgram-b.sock");
    let _ = std::fs::remove_file(&pa);
    let _ = std::fs::remove_file(&pb);
    let a = UnixDatagram::bind(&pa).unwrap();
    let b = UnixDatagram::bind(&pb).unwrap();
    a.send_to(b"dgram", &pb).unwrap();
    let mut buf = [0u8; 16];
    let (n, from) = b.recv_from(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"dgram");
    assert_eq!(from.as_pathname(), Some(pa.as_path()));

    let (x, y) = UnixDatagram::pair().unwrap();
    x.send(b"p").unwrap();
    let n = y.recv(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"p");
    std::fs::remove_file(&pa).unwrap();
    std::fs::remove_file(&pb).unwrap();
    Ok(())
}

// ---------------------------------------------------------------- processes

fn process_output() -> TestResult {
    let out = Command::new("/bin/sh").args(["-c", "echo out; echo err >&2"]).output().unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout), "out\n");
    assert_eq!(String::from_utf8_lossy(&out.stderr), "err\n");
    let out = Command::new("/bin/sh")
        .args(["-c", "echo $BB10_TEST_VAR"])
        .env("BB10_TEST_VAR", "from-rust")
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), "from-rust\n");
    Ok(())
}

fn process_stdin_pipe() -> TestResult {
    let mut child = Command::new("/bin/cat")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let data: Vec<u8> = (0..20000u32).map(|i| b'a' + (i % 26) as u8).collect();
    let mut stdin = child.stdin.take().unwrap();
    let d2 = data.clone();
    let w = thread::spawn(move || stdin.write_all(&d2).unwrap());
    let out = child.wait_with_output().unwrap();
    w.join().unwrap();
    assert!(out.status.success());
    assert!(out.stdout == data, "cat returned {} bytes", out.stdout.len());
    Ok(())
}

fn process_exit_status() -> TestResult {
    let st = Command::new("/bin/sh").args(["-c", "exit 3"]).status().unwrap();
    assert_eq!(st.code(), Some(3));
    let e = Command::new("/no/such/binary").status().unwrap_err();
    assert_eq!(e.kind(), ErrorKind::NotFound, "{e:?}");
    // BB10 keeps sleep in /usr/bin; a bare name also exercises the PATH search.
    let mut c = Command::new("sleep").arg("30").spawn().unwrap();
    c.kill().unwrap();
    let st = c.wait().unwrap();
    assert!(!st.success());
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(st.signal(), Some(9), "{st:?}");
    Ok(())
}

fn process_current_exe() -> TestResult {
    // Reads /proc/self/exefile on nto.
    let exe = std::env::current_exe().unwrap();
    println!("current_exe = {}", exe.display());
    assert!(exe.is_absolute());
    assert_eq!(exe.file_name().and_then(|n| n.to_str()), Some("std-tests"));
    let out = Command::new(&exe).arg("--list").output().unwrap();
    let list = String::from_utf8_lossy(&out.stdout);
    assert!(list.lines().any(|l| l == "process_current_exe"));
    let _ = io::stdout().flush();
    Ok(())
}
