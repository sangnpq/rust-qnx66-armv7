//! Runtime tests for `tokio` 1.x (features = "full") on BB10.3.3 (Q10).
//!
//! tokio runs on the BB10-patched `mio` (poll selector) and `socket2`
//! (`patches/crates/`). Each test runs in its own child process (`--run <name>`)
//! because the target uses `panic = abort`, and so signal and process tests start clean.
//! Usage: `tokio-tests [filter] | --list | --run <name>`.

use std::os::fd::AsRawFd;
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpSocket, TcpStream, UdpSocket, UnixDatagram, UnixListener, UnixStream};
use tokio::sync::{broadcast, mpsc, oneshot, watch, Barrier, Mutex, Notify, RwLock, Semaphore};
use tokio::task::JoinSet;
use tokio::time::{self, Instant};

type TestFn = fn();

const TESTS: &[(&str, TestFn)] = &[
    ("rt_current_thread", rt_current_thread),
    ("rt_multi_thread_spawn", rt_multi_thread_spawn),
    ("rt_spawn_blocking", rt_spawn_blocking),
    ("time_sleep_interval_timeout", time_sleep_interval_timeout),
    ("sync_channels", sync_channels),
    ("sync_locks_notify", sync_locks_notify),
    ("task_select_abort_local", task_select_abort_local),
    ("tcp_echo_100_clients", tcp_echo_100_clients),
    ("tcp_split_and_shutdown", tcp_split_and_shutdown),
    ("tcp_socket_options", tcp_socket_options),
    ("tcp_connect_refused", tcp_connect_refused),
    ("udp_round_trip", udp_round_trip),
    ("unix_stream_datagram", unix_stream_datagram),
    ("dns_lookup_host", dns_lookup_host),
    ("io_util", io_util),
    ("fs_ops", fs_ops),
    ("process_output_stdin", process_output_stdin),
    ("process_many_children", process_many_children),
    ("process_kill", process_kill),
    ("signal_sigusr1", signal_sigusr1),
    ("socket2_bb10_paths", socket2_bb10_paths),
];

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
        let start = std::time::Instant::now();
        let mut child = std::process::Command::new(&exe)
            .args(["--run", name])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn test");
        let deadline = start + Duration::from_secs(60);
        let status = loop {
            if let Some(st) = child.try_wait().unwrap() {
                break Some(st);
            }
            if std::time::Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let out = child.wait_with_output().unwrap();
        let ok = status.is_some_and(|s| s.success());
        if ok { pass += 1 } else { fail += 1 }
        println!("{} {name} ({} ms)", if ok { "PASS" } else { "FAIL" }, start.elapsed().as_millis());
        match status {
            None => println!("    timed out"),
            Some(st) if !st.success() => println!("    {st}"),
            _ => {}
        }
        let text = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            println!("    {line}");
        }
    }
    println!("tokio-tests: {pass} passed, {fail} failed");
    std::process::exit(if fail == 0 { 0 } else { 1 });
}

fn multi() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap()
}

fn tmp_path(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("tokio-tests-{}-{tag}", std::process::id()))
}

/// Directory tests use $HOME (qnx6fs). BB10 /tmp is /dev/shmem: mkdir and rmdir fail
/// there, and directories only appear implicitly while a file path contains them.
fn home_path(tag: &str) -> std::path::PathBuf {
    let home = std::env::var_os("HOME").expect("HOME");
    std::path::PathBuf::from(home).join(format!("tokio-tests-{}-{tag}", std::process::id()))
}

// ------------------------------------------------------------------ runtime

fn rt_current_thread() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let sum = rt.block_on(async {
        let hs: Vec<_> = (0..1000u64).map(|i| tokio::spawn(async move { i })).collect();
        let mut s = 0;
        for h in hs {
            s += h.await.unwrap();
        }
        s
    });
    assert_eq!(sum, 999 * 1000 / 2);
}

fn rt_multi_thread_spawn() {
    let rt = multi();
    let threads = rt.block_on(async {
        let seen = Arc::new(std::sync::Mutex::new(std::collections::HashSet::new()));
        let mut set = JoinSet::new();
        for _ in 0..2000 {
            let seen = seen.clone();
            set.spawn(async move {
                seen.lock().unwrap().insert(std::thread::current().id());
                tokio::task::yield_now().await;
            });
        }
        while let Some(r) = set.join_next().await {
            r.unwrap();
        }
        let n = seen.lock().unwrap().len();
        n
    });
    println!("tasks ran on {threads} worker threads");
    assert!(threads >= 2, "multi-thread runtime used {threads} thread");
}

fn rt_spawn_blocking() {
    multi().block_on(async {
        let hs: Vec<_> = (0..16)
            .map(|i| {
                tokio::task::spawn_blocking(move || {
                    std::thread::sleep(Duration::from_millis(50));
                    i * 2
                })
            })
            .collect();
        let start = Instant::now();
        let mut s = 0;
        for h in hs {
            s += h.await.unwrap();
        }
        assert_eq!(s, (0..16).map(|i| i * 2).sum());
        // 16 x 50 ms in parallel on the blocking pool, not serially.
        assert!(start.elapsed() < Duration::from_millis(600), "{:?}", start.elapsed());
        let v = tokio::task::block_in_place(|| 41 + 1);
        assert_eq!(v, 42);
    });
}

// ------------------------------------------------------------------ time

fn time_sleep_interval_timeout() {
    multi().block_on(async {
        let start = Instant::now();
        time::sleep(Duration::from_millis(100)).await;
        let e = start.elapsed();
        assert!(e >= Duration::from_millis(100) && e < Duration::from_secs(2), "{e:?}");

        let mut iv = time::interval(Duration::from_millis(20));
        let start = Instant::now();
        for _ in 0..10 {
            iv.tick().await;
        }
        let e = start.elapsed();
        assert!(e >= Duration::from_millis(170) && e < Duration::from_secs(2), "interval {e:?}");

        let r = time::timeout(Duration::from_millis(50), time::sleep(Duration::from_secs(10))).await;
        assert!(r.is_err());
        let r = time::timeout(Duration::from_secs(5), async { 7 }).await;
        assert_eq!(r.unwrap(), 7);

        // Many timers at once.
        let mut set = JoinSet::new();
        for i in 0..500u64 {
            set.spawn(async move {
                time::sleep(Duration::from_millis(i % 50)).await;
                i
            });
        }
        let mut n = 0;
        while let Some(r) = set.join_next().await {
            r.unwrap();
            n += 1;
        }
        assert_eq!(n, 500);
    });
}

// ------------------------------------------------------------------ sync and tasks

fn sync_channels() {
    multi().block_on(async {
        let (tx, mut rx) = mpsc::channel::<u32>(8);
        for p in 0..4u32 {
            let tx = tx.clone();
            tokio::spawn(async move {
                for i in 0..250 {
                    tx.send(p * 1000 + i).await.unwrap();
                }
            });
        }
        drop(tx);
        let mut got = Vec::new();
        while let Some(v) = rx.recv().await {
            got.push(v);
        }
        assert_eq!(got.len(), 1000);

        let (otx, orx) = oneshot::channel();
        tokio::spawn(async move { otx.send("done").unwrap() });
        assert_eq!(orx.await.unwrap(), "done");

        let (btx, _) = broadcast::channel(16);
        let mut subs: Vec<_> = (0..4).map(|_| btx.subscribe()).collect();
        btx.send(5u8).unwrap();
        for s in &mut subs {
            assert_eq!(s.recv().await.unwrap(), 5);
        }

        let (wtx, mut wrx) = watch::channel(0);
        tokio::spawn(async move {
            for i in 1..=10 {
                wtx.send(i).unwrap();
                time::sleep(Duration::from_millis(1)).await;
            }
        });
        while *wrx.borrow_and_update() != 10 {
            wrx.changed().await.unwrap();
        }
    });
}

fn sync_locks_notify() {
    multi().block_on(async {
        let m = Arc::new(Mutex::new(0u64));
        let mut set = JoinSet::new();
        for _ in 0..8 {
            let m = m.clone();
            set.spawn(async move {
                for _ in 0..1000 {
                    *m.lock().await += 1;
                }
            });
        }
        while set.join_next().await.is_some() {}
        assert_eq!(*m.lock().await, 8000);

        let rw = Arc::new(RwLock::new(1));
        {
            let a = rw.read().await;
            let b = rw.read().await;
            assert_eq!(*a + *b, 2);
        }
        *rw.write().await = 5;
        assert_eq!(*rw.read().await, 5);

        let notify = Arc::new(Notify::new());
        let n2 = notify.clone();
        let h = tokio::spawn(async move { n2.notified().await });
        time::sleep(Duration::from_millis(20)).await;
        notify.notify_one();
        time::timeout(Duration::from_secs(5), h).await.unwrap().unwrap();

        let sem = Arc::new(Semaphore::new(3));
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let mut set = JoinSet::new();
        for _ in 0..20 {
            let (sem, active, peak) = (sem.clone(), active.clone(), peak.clone());
            set.spawn(async move {
                let _p = sem.acquire().await.unwrap();
                let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                time::sleep(Duration::from_millis(5)).await;
                active.fetch_sub(1, Ordering::SeqCst);
            });
        }
        while set.join_next().await.is_some() {}
        assert!(peak.load(Ordering::SeqCst) <= 3);

        let b = Arc::new(Barrier::new(5));
        let mut set = JoinSet::new();
        for _ in 0..5 {
            let b = b.clone();
            set.spawn(async move { b.wait().await.is_leader() });
        }
        let mut leaders = 0;
        while let Some(r) = set.join_next().await {
            leaders += r.unwrap() as usize;
        }
        assert_eq!(leaders, 1);
    });
}

tokio::task_local! {
    static REQUEST_ID: u32;
}

fn task_select_abort_local() {
    multi().block_on(async {
        let r = tokio::select! {
            _ = time::sleep(Duration::from_secs(10)) => "slow",
            _ = time::sleep(Duration::from_millis(10)) => "fast",
        };
        assert_eq!(r, "fast");

        let h = tokio::spawn(async { time::sleep(Duration::from_secs(60)).await });
        h.abort();
        assert!(h.await.unwrap_err().is_cancelled());

        let v = REQUEST_ID
            .scope(42, async {
                tokio::task::yield_now().await;
                REQUEST_ID.get()
            })
            .await;
        assert_eq!(v, 42);
    });
}

// ------------------------------------------------------------------ network

fn tcp_echo_100_clients() {
    multi().block_on(async {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                tokio::spawn(async move {
                    let (mut r, mut w) = s.split();
                    tokio::io::copy(&mut r, &mut w).await.unwrap();
                });
            }
        });
        let mut set = JoinSet::new();
        for i in 0..100u32 {
            set.spawn(async move {
                let mut c = TcpStream::connect(addr).await.unwrap();
                let data: Vec<u8> = (0..16384u32).map(|j| ((i + j) % 251) as u8).collect();
                let (mut r, mut w) = c.split();
                let write = async {
                    w.write_all(&data).await.unwrap();
                    w.shutdown().await.unwrap();
                };
                let mut got = Vec::new();
                let read = r.read_to_end(&mut got);
                let (_, n) = tokio::join!(write, read);
                n.unwrap();
                assert!(got == data, "client {i} got different bytes");
            });
        }
        let mut n = 0;
        while let Some(r) = set.join_next().await {
            r.unwrap();
            n += 1;
        }
        assert_eq!(n, 100);
    });
}

fn tcp_split_and_shutdown() {
    multi().block_on(async {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let c = TcpStream::connect(l.local_addr().unwrap()).await.unwrap();
        let (s, peer) = l.accept().await.unwrap();
        assert_eq!(peer, c.local_addr().unwrap());
        let (mut cr, mut cw) = c.into_split();
        let (mut sr, mut sw) = s.into_split();
        let t = tokio::spawn(async move {
            cw.write_all(b"owned halves").await.unwrap();
            cw.shutdown().await.unwrap();
        });
        let mut got = String::new();
        sr.read_to_string(&mut got).await.unwrap();
        assert_eq!(got, "owned halves");
        t.await.unwrap();
        sw.write_all(b"ok").await.unwrap();
        drop(sw);
        let mut back = Vec::new();
        cr.read_to_end(&mut back).await.unwrap();
        assert_eq!(back, b"ok");
    });
}

fn tcp_socket_options() {
    multi().block_on(async {
        let sock = TcpSocket::new_v4().unwrap();
        sock.set_reuseaddr(true).unwrap();
        assert!(sock.reuseaddr().unwrap());
        sock.set_keepalive(true).unwrap();
        assert!(sock.keepalive().unwrap());
        sock.set_recv_buffer_size(65536).unwrap();
        assert!(sock.recv_buffer_size().unwrap() >= 32768);
        sock.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let l = sock.listen(16).unwrap();
        let c = TcpSocket::new_v4().unwrap().connect(l.local_addr().unwrap()).await.unwrap();
        c.set_nodelay(true).unwrap();
        assert!(c.nodelay().unwrap());
        c.set_ttl(50).unwrap();
        assert_eq!(c.ttl().unwrap(), 50);
        let (s, _) = l.accept().await.unwrap();
        let mut buf = [0u8; 4];
        assert!(s.try_read(&mut buf).is_err()); // WouldBlock
        c.try_write(b"try!").unwrap();
        s.readable().await.unwrap();
        let mut got = 0;
        while got < 4 {
            match s.try_read(&mut buf[got..]) {
                Ok(n) => got += n,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => s.readable().await.unwrap(),
                Err(e) => panic!("{e}"),
            }
        }
        assert_eq!(&buf, b"try!");
    });
}

fn tcp_connect_refused() {
    multi().block_on(async {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let e = TcpStream::connect(("127.0.0.1", port)).await.unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::ConnectionRefused, "{e:?}");
    });
}

fn udp_round_trip() {
    multi().block_on(async {
        let a = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let b = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let ba = b.local_addr().unwrap();
        let echo = tokio::spawn(async move {
            let mut buf = [0u8; 2048];
            for _ in 0..50 {
                let (n, from) = b.recv_from(&mut buf).await.unwrap();
                b.send_to(&buf[..n], from).await.unwrap();
            }
        });
        a.connect(ba).await.unwrap();
        let mut buf = [0u8; 2048];
        for i in 0..50u8 {
            a.send(&[i; 1000]).await.unwrap();
            let n = time::timeout(Duration::from_secs(5), a.recv(&mut buf)).await.unwrap().unwrap();
            assert_eq!(&buf[..n], &[i; 1000][..]);
        }
        echo.await.unwrap();
    });
}

fn unix_stream_datagram() {
    multi().block_on(async {
        let path = tmp_path("stream.sock");
        let _ = std::fs::remove_file(&path);
        let l = UnixListener::bind(&path).unwrap();
        let p2 = path.clone();
        let client = tokio::spawn(async move {
            let mut c = UnixStream::connect(&p2).await.unwrap();
            c.write_all(b"tokio unix").await.unwrap();
            c.shutdown().await.unwrap();
            let mut back = String::new();
            c.read_to_string(&mut back).await.unwrap();
            back
        });
        let (mut s, _) = l.accept().await.unwrap();
        let mut got = String::new();
        s.read_to_string(&mut got).await.unwrap();
        s.write_all(got.to_uppercase().as_bytes()).await.unwrap();
        drop(s);
        assert_eq!(client.await.unwrap(), "TOKIO UNIX");
        std::fs::remove_file(&path).unwrap();

        let (a, b) = UnixStream::pair().unwrap();
        let (mut a, mut b) = (a, b);
        a.write_all(b"pair").await.unwrap();
        let mut buf = [0u8; 4];
        b.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"pair");

        let (x, y) = UnixDatagram::pair().unwrap();
        x.send(b"dg").await.unwrap();
        let mut buf = [0u8; 4];
        let n = y.recv(&mut buf).await.unwrap();
        assert_eq!(&buf[..n], b"dg");
    });
}

fn dns_lookup_host() {
    multi().block_on(async {
        let addrs: Vec<_> = tokio::net::lookup_host("localhost:8080").await.unwrap().collect();
        println!("localhost:8080 -> {addrs:?}");
        assert!(!addrs.is_empty() && addrs.iter().all(|a| a.ip().is_loopback()));
        assert!(tokio::net::lookup_host("no-such-host.invalid:80").await.is_err());
    });
}

// ------------------------------------------------------------------ io, fs, process, signal

fn io_util() {
    multi().block_on(async {
        let (mut a, b) = tokio::io::duplex(64);
        let w = tokio::spawn(async move {
            for i in 0..100 {
                a.write_all(format!("line {i}\n").as_bytes()).await.unwrap();
            }
        });
        let mut lines = BufReader::new(b).lines();
        let mut n = 0;
        while let Some(l) = lines.next_line().await.unwrap() {
            assert_eq!(l, format!("line {n}"));
            n += 1;
        }
        w.await.unwrap();
        assert_eq!(n, 100);
    });
}

fn fs_ops() {
    multi().block_on(async {
        let dir = home_path("dir");
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(dir.join("sub")).await.unwrap();
        let f = dir.join("sub/a.txt");
        tokio::fs::write(&f, b"tokio fs").await.unwrap();
        assert_eq!(tokio::fs::read(&f).await.unwrap(), b"tokio fs");
        let md = tokio::fs::metadata(&f).await.unwrap();
        assert_eq!(md.len(), 8);
        let mut file = tokio::fs::OpenOptions::new().append(true).open(&f).await.unwrap();
        file.write_all(b"!").await.unwrap();
        file.sync_all().await.unwrap();
        drop(file);
        let g = dir.join("b.txt");
        tokio::fs::rename(&f, &g).await.unwrap();
        assert_eq!(tokio::fs::read_to_string(&g).await.unwrap(), "tokio fs!");
        let mut rd = tokio::fs::read_dir(&dir).await.unwrap();
        let mut names = Vec::new();
        while let Some(e) = rd.next_entry().await.unwrap() {
            names.push(e.file_name().into_string().unwrap());
        }
        names.sort();
        assert_eq!(names, vec!["b.txt", "sub"]);
        tokio::fs::remove_dir_all(&dir).await.unwrap();
        assert!(tokio::fs::metadata(&dir).await.is_err());
    });
}

fn process_output_stdin() {
    multi().block_on(async {
        let out = tokio::process::Command::new("/bin/sh")
            .args(["-c", "echo out; echo err >&2; exit 4"])
            .output()
            .await
            .unwrap();
        assert_eq!(out.status.code(), Some(4));
        assert_eq!(out.stdout, b"out\n");
        assert_eq!(out.stderr, b"err\n");

        let mut child = tokio::process::Command::new("/bin/cat")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let data: Vec<u8> = (0..50000u32).map(|i| b'a' + (i % 26) as u8).collect();
        let d2 = data.clone();
        let w = tokio::spawn(async move {
            stdin.write_all(&d2).await.unwrap();
        });
        let out = child.wait_with_output().await.unwrap();
        w.await.unwrap();
        assert!(out.status.success());
        assert!(out.stdout == data);
    });
}

fn process_many_children() {
    // Child reaping goes through SIGCHLD + the orphan queue on non-Linux targets.
    multi().block_on(async {
        let mut set = JoinSet::new();
        for i in 0..20 {
            set.spawn(async move {
                let st = tokio::process::Command::new("/bin/sh")
                    .args(["-c", &format!("exit {}", i % 7)])
                    .status()
                    .await
                    .unwrap();
                assert_eq!(st.code(), Some(i % 7));
            });
        }
        let start = Instant::now();
        while let Some(r) = set.join_next().await {
            r.unwrap();
        }
        println!("20 children reaped in {:?}", start.elapsed());
    });
}

fn process_kill() {
    multi().block_on(async {
        let mut child = tokio::process::Command::new("sleep").arg("30").spawn().unwrap();
        let start = Instant::now();
        child.kill().await.unwrap();
        let st = child.wait().await.unwrap();
        assert!(!st.success());
        assert!(start.elapsed() < Duration::from_secs(5));
        let r = time::timeout(
            Duration::from_millis(200),
            tokio::process::Command::new("sleep").arg("30").kill_on_drop(true).status(),
        )
        .await;
        assert!(r.is_err(), "sleep 30 finished early?");
    });
}

unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
    fn getpid() -> i32;
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
}

fn signal_sigusr1() {
    use tokio::signal::unix::{signal, SignalKind};
    multi().block_on(async {
        let mut usr1 = signal(SignalKind::user_defined1()).unwrap();
        for i in 0..3 {
            unsafe { kill(getpid(), 16 /* SIGUSR1 on QNX */) };
            time::timeout(Duration::from_secs(5), usr1.recv())
                .await
                .unwrap_or_else(|_| panic!("SIGUSR1 #{i} not delivered"))
                .unwrap();
        }
    });
}

/// The three socket2 code paths patched for BB10: TCP_KEEPALIVE for the keepalive time,
/// try_clone without F_DUPFD_CLOEXEC, and FD_CLOEXEC without SOCK_CLOEXEC.
fn socket2_bb10_paths() {
    use socket2::{Domain, Protocol, Socket, TcpKeepalive, Type};
    let s = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP)).unwrap();
    let cloexec = |fd: i32| unsafe { fcntl(fd, 1 /* F_GETFD */) } & 1 != 0;
    assert!(cloexec(s.as_raw_fd()), "Socket::new lacks FD_CLOEXEC");
    s.set_tcp_keepalive(&TcpKeepalive::new().with_time(Duration::from_secs(77))).unwrap();
    assert!(s.keepalive().unwrap());
    let t = s.tcp_keepalive_time().unwrap();
    println!("tcp_keepalive_time = {t:?}");
    assert_eq!(t, Duration::from_secs(77));
    let c = s.try_clone().unwrap();
    assert_ne!(c.as_raw_fd(), s.as_raw_fd());
    assert!(cloexec(c.as_raw_fd()), "try_clone lacks FD_CLOEXEC");
    let (a, b) = Socket::pair(Domain::UNIX, Type::STREAM, None).unwrap();
    assert!(cloexec(a.as_raw_fd()) && cloexec(b.as_raw_fd()), "Socket::pair lacks FD_CLOEXEC");
}
