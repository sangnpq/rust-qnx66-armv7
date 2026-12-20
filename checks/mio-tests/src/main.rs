//! Runtime tests for `mio` 1.x on BB10.3.3 (Q10).
//!
//! On `target_os = "nto"` mio uses its `poll(2)` selector and a pipe-based waker. The BB10
//! patch (`patches/crates/mio-1.2.6.patch`) only changes close-on-exec handling, because BB10
//! has no `SOCK_CLOEXEC`.
//!
//! Each test runs in its own child process (`--run <name>`) because the target uses
//! `panic = abort`. Usage: `mio-tests [filter] | --list | --run <name>`.

use std::collections::HashMap;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr};
use std::os::fd::AsRawFd;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use mio::event::Event;
use mio::net::{TcpListener, TcpStream, UdpSocket, UnixDatagram, UnixListener, UnixStream};
use mio::unix::SourceFd;
use mio::{Events, Interest, Poll, Token, Waker};

type TestFn = fn();

const TESTS: &[(&str, TestFn)] = &[
    ("poll_timeout", poll_timeout),
    ("waker_cross_thread", waker_cross_thread),
    ("waker_coalesce", waker_coalesce),
    ("tcp_accept_burst", tcp_accept_burst),
    ("tcp_connect_writable", tcp_connect_writable),
    ("tcp_connect_refused", tcp_connect_refused),
    ("tcp_echo_event_loop", tcp_echo_event_loop),
    ("tcp_peer_close", tcp_peer_close),
    ("tcp_reregister_deregister", tcp_reregister_deregister),
    ("udp_events", udp_events),
    ("unix_stream_events", unix_stream_events),
    ("unix_pair_and_datagram", unix_pair_and_datagram),
    ("pipe_1mib", pipe_1mib),
    ("source_fd", source_fd),
    ("register_from_other_thread", register_from_other_thread),
    ("fd_flags_cloexec_nonblock", fd_flags_cloexec_nonblock),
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
        let start = Instant::now();
        let mut child = Command::new(&exe)
            .args(["--run", name])
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("spawn test");
        // 30 s per test, then kill.
        let deadline = Instant::now() + Duration::from_secs(30);
        let status = loop {
            if let Some(st) = child.try_wait().unwrap() {
                break Some(st);
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            thread::sleep(Duration::from_millis(20));
        };
        let out = child.wait_with_output().unwrap();
        let ms = start.elapsed().as_millis();
        let ok = status.is_some_and(|s| s.success());
        if ok { pass += 1 } else { fail += 1 }
        println!("{} {name} ({ms} ms)", if ok { "PASS" } else { "FAIL" });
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
    println!("mio-tests: {pass} passed, {fail} failed");
    std::process::exit(if fail == 0 { 0 } else { 1 });
}

fn local() -> SocketAddr {
    (Ipv4Addr::LOCALHOST, 0).into()
}

fn tmp_path(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("mio-tests-{}-{tag}", std::process::id()))
}

/// Poll until `pred` accepts an event or the deadline passes.
fn wait_for(poll: &mut Poll, events: &mut Events, what: &str, mut pred: impl FnMut(&Event) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "timed out waiting for {what}");
        poll.poll(events, Some(left)).unwrap();
        if events.iter().any(&mut pred) {
            return;
        }
    }
}

fn would_block<T>(r: io::Result<T>) -> bool {
    matches!(r, Err(ref e) if e.kind() == ErrorKind::WouldBlock)
}

// ------------------------------------------------------------------ poll and waker

fn poll_timeout() {
    let mut poll = Poll::new().unwrap();
    let mut events = Events::with_capacity(8);
    let start = Instant::now();
    poll.poll(&mut events, Some(Duration::from_millis(100))).unwrap();
    let e = start.elapsed();
    assert!(events.is_empty());
    assert!(e >= Duration::from_millis(90) && e < Duration::from_secs(3), "{e:?}");
    // Zero timeout returns at once.
    let start = Instant::now();
    poll.poll(&mut events, Some(Duration::ZERO)).unwrap();
    assert!(start.elapsed() < Duration::from_millis(500));
}

fn waker_cross_thread() {
    const WAKE: Token = Token(7);
    let mut poll = Poll::new().unwrap();
    let waker = Arc::new(Waker::new(poll.registry(), WAKE).unwrap());
    let w = waker.clone();
    let t = thread::spawn(move || {
        thread::sleep(Duration::from_millis(100));
        w.wake().unwrap();
    });
    let mut events = Events::with_capacity(8);
    let start = Instant::now();
    wait_for(&mut poll, &mut events, "waker", |e| e.token() == WAKE);
    let e = start.elapsed();
    assert!(e >= Duration::from_millis(80) && e < Duration::from_secs(3), "{e:?}");
    t.join().unwrap();
}

fn waker_coalesce() {
    const WAKE: Token = Token(1);
    let mut poll = Poll::new().unwrap();
    let waker = Waker::new(poll.registry(), WAKE).unwrap();
    for _ in 0..1000 {
        waker.wake().unwrap();
    }
    let mut events = Events::with_capacity(8);
    wait_for(&mut poll, &mut events, "waker", |e| e.token() == WAKE);
    // After the wake is consumed the poller goes quiet again.
    poll.poll(&mut events, Some(Duration::from_millis(100))).unwrap();
    assert!(events.iter().all(|e| e.token() != WAKE), "waker fired again without wake()");
    waker.wake().unwrap();
    wait_for(&mut poll, &mut events, "second wake", |e| e.token() == WAKE);
}

// ------------------------------------------------------------------ TCP

fn tcp_accept_burst() {
    const LISTENER: Token = Token(0);
    let mut poll = Poll::new().unwrap();
    let mut l = TcpListener::bind(local()).unwrap();
    let addr = l.local_addr().unwrap();
    poll.registry().register(&mut l, LISTENER, Interest::READABLE).unwrap();
    assert!(would_block(l.accept()));

    let clients: Vec<_> = (0..20).map(|_| std::net::TcpStream::connect(addr).unwrap()).collect();
    let mut events = Events::with_capacity(16);
    let mut accepted = 0;
    let deadline = Instant::now() + Duration::from_secs(5);
    while accepted < clients.len() {
        assert!(Instant::now() < deadline, "accepted only {accepted}");
        poll.poll(&mut events, Some(Duration::from_millis(500))).unwrap();
        for e in &events {
            assert_eq!(e.token(), LISTENER);
            loop {
                match l.accept() {
                    Ok((_s, peer)) => {
                        assert!(peer.ip().is_loopback());
                        accepted += 1;
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) => panic!("accept: {e}"),
                }
            }
        }
    }
}

fn tcp_connect_writable() {
    const CLIENT: Token = Token(1);
    let mut poll = Poll::new().unwrap();
    let l = std::net::TcpListener::bind(local()).unwrap();
    let mut c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    poll.registry().register(&mut c, CLIENT, Interest::WRITABLE).unwrap();
    let mut events = Events::with_capacity(8);
    wait_for(&mut poll, &mut events, "connect writable", |e| e.token() == CLIENT && e.is_writable());
    assert!(c.take_error().unwrap().is_none());
    assert_eq!(c.peer_addr().unwrap(), l.local_addr().unwrap());
    let (mut s, _) = l.accept().unwrap();
    c.write_all(b"hi").unwrap();
    let mut b = [0u8; 2];
    s.read_exact(&mut b).unwrap();
    assert_eq!(&b, b"hi");
}

fn tcp_connect_refused() {
    const CLIENT: Token = Token(1);
    let port = std::net::TcpListener::bind(local()).unwrap().local_addr().unwrap().port();
    let mut poll = Poll::new().unwrap();
    let mut c = match TcpStream::connect((Ipv4Addr::LOCALHOST, port).into()) {
        Ok(c) => c,
        Err(e) => {
            // Loopback may refuse synchronously.
            assert_eq!(e.kind(), ErrorKind::ConnectionRefused, "{e:?}");
            return;
        }
    };
    poll.registry().register(&mut c, CLIENT, Interest::READABLE | Interest::WRITABLE).unwrap();
    let mut events = Events::with_capacity(8);
    wait_for(&mut poll, &mut events, "connect error", |e| e.token() == CLIENT);
    let err = c.take_error().unwrap().or_else(|| c.peer_addr().err());
    let err = err.expect("no error reported for a refused connect");
    println!("refused connect reported as: {err}");
    assert!(
        matches!(err.kind(), ErrorKind::ConnectionRefused | ErrorKind::NotConnected),
        "{err:?}"
    );
}

/// One thread, one Poll: a server and 8 clients exchange 64 KiB each with partial reads
/// and writes, WRITABLE interest only while output is pending.
fn tcp_echo_event_loop() {
    const LISTENER: Token = Token(0);
    const N: usize = 8;
    const SIZE: usize = 64 * 1024;

    struct Conn {
        sock: TcpStream,
        out: Vec<u8>,
        got: Vec<u8>,
        sent: usize,
        client: bool,
    }

    let mut poll = Poll::new().unwrap();
    let mut l = TcpListener::bind(local()).unwrap();
    let addr = l.local_addr().unwrap();
    poll.registry().register(&mut l, LISTENER, Interest::READABLE).unwrap();

    let payload: Vec<u8> = (0..SIZE as u32).map(|i| (i * 7 % 253) as u8).collect();
    let mut conns: HashMap<Token, Conn> = HashMap::new();
    let mut next = 1;
    for _ in 0..N {
        let mut sock = TcpStream::connect(addr).unwrap();
        let t = Token(next);
        next += 1;
        poll.registry()
            .register(&mut sock, t, Interest::READABLE | Interest::WRITABLE)
            .unwrap();
        conns.insert(t, Conn { sock, out: payload.clone(), got: Vec::new(), sent: 0, client: true });
    }

    let mut events = Events::with_capacity(64);
    let mut buf = vec![0u8; 8192];
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let done = conns.values().filter(|c| c.client && c.got.len() == SIZE).count();
        if done == N {
            break;
        }
        assert!(Instant::now() < deadline, "only {done}/{N} clients finished");
        poll.poll(&mut events, Some(Duration::from_millis(500))).unwrap();
        for e in &events {
            if e.token() == LISTENER {
                loop {
                    match l.accept() {
                        Ok((mut sock, _)) => {
                            let t = Token(next);
                            next += 1;
                            poll.registry().register(&mut sock, t, Interest::READABLE).unwrap();
                            conns.insert(
                                t,
                                Conn { sock, out: Vec::new(), got: Vec::new(), sent: 0, client: false },
                            );
                        }
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) => panic!("accept: {e}"),
                    }
                }
                continue;
            }
            let t = e.token();
            let c = conns.get_mut(&t).unwrap();
            if e.is_readable() {
                loop {
                    match c.sock.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if c.client {
                                c.got.extend_from_slice(&buf[..n]);
                            } else {
                                c.out.extend_from_slice(&buf[..n]); // echo back
                            }
                        }
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) => panic!("read: {e}"),
                    }
                }
            }
            // Write whatever is pending (servers echo, clients send the payload).
            while c.sent < c.out.len() {
                match c.sock.write(&c.out[c.sent..]) {
                    Ok(n) => c.sent += n,
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) => panic!("write: {e}"),
                }
            }
            let want = if c.sent < c.out.len() {
                Interest::READABLE | Interest::WRITABLE
            } else {
                Interest::READABLE
            };
            poll.registry().reregister(&mut c.sock, t, want).unwrap();
        }
    }
    for c in conns.values().filter(|c| c.client) {
        assert!(c.got == payload, "client received different bytes");
    }
}

fn tcp_peer_close() {
    const CLIENT: Token = Token(1);
    let mut poll = Poll::new().unwrap();
    let l = std::net::TcpListener::bind(local()).unwrap();
    let mut c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let (mut s, _) = l.accept().unwrap();
    poll.registry().register(&mut c, CLIENT, Interest::READABLE).unwrap();
    s.write_all(b"last").unwrap();
    drop(s);
    let mut events = Events::with_capacity(8);
    let mut got = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(5);
    'outer: loop {
        assert!(Instant::now() < deadline, "no EOF, got {got:?}");
        poll.poll(&mut events, Some(Duration::from_millis(500))).unwrap();
        for e in &events {
            assert_eq!(e.token(), CLIENT);
            let mut b = [0u8; 64];
            loop {
                match c.read(&mut b) {
                    Ok(0) => break 'outer,
                    Ok(n) => got.extend_from_slice(&b[..n]),
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) => panic!("read: {e}"),
                }
            }
        }
    }
    assert_eq!(got, b"last");
}

fn tcp_reregister_deregister() {
    const CLIENT: Token = Token(1);
    const CLIENT2: Token = Token(2);
    let mut poll = Poll::new().unwrap();
    let l = std::net::TcpListener::bind(local()).unwrap();
    let mut c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    let (mut s, _) = l.accept().unwrap();
    let mut events = Events::with_capacity(8);

    poll.registry().register(&mut c, CLIENT, Interest::READABLE).unwrap();
    s.write_all(b"x").unwrap();
    wait_for(&mut poll, &mut events, "readable", |e| e.token() == CLIENT && e.is_readable());

    // Same socket, new token: events must carry the new token.
    poll.registry().reregister(&mut c, CLIENT2, Interest::READABLE).unwrap();
    s.write_all(b"y").unwrap();
    wait_for(&mut poll, &mut events, "readable under new token", |e| e.token() == CLIENT2);

    // After deregister nothing arrives even with data pending.
    poll.registry().deregister(&mut c).unwrap();
    s.write_all(b"z").unwrap();
    poll.poll(&mut events, Some(Duration::from_millis(200))).unwrap();
    assert!(events.is_empty(), "event after deregister");
    let mut b = [0u8; 8];
    let n = c.read(&mut b).unwrap();
    assert!(n >= 1);
}

// ------------------------------------------------------------------ UDP

fn udp_events() {
    const A: Token = Token(1);
    const B: Token = Token(2);
    let mut poll = Poll::new().unwrap();
    let mut a = UdpSocket::bind(local()).unwrap();
    let mut b = UdpSocket::bind(local()).unwrap();
    poll.registry().register(&mut a, A, Interest::WRITABLE).unwrap();
    poll.registry().register(&mut b, B, Interest::READABLE).unwrap();
    let mut events = Events::with_capacity(8);
    wait_for(&mut poll, &mut events, "udp writable", |e| e.token() == A && e.is_writable());
    assert!(would_block(b.recv_from(&mut [0u8; 8])));

    for i in 0..10u8 {
        a.send_to(&[i; 100], b.local_addr().unwrap()).unwrap();
    }
    let mut got = 0;
    let deadline = Instant::now() + Duration::from_secs(5);
    while got < 10 {
        assert!(Instant::now() < deadline, "got {got}/10 datagrams");
        poll.poll(&mut events, Some(Duration::from_millis(500))).unwrap();
        for e in &events {
            if e.token() != B {
                continue;
            }
            let mut buf = [0u8; 200];
            loop {
                match b.recv_from(&mut buf) {
                    Ok((n, from)) => {
                        assert_eq!(n, 100);
                        assert_eq!(from, a.local_addr().unwrap());
                        got += 1;
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) => panic!("recv_from: {e}"),
                }
            }
        }
    }
    a.connect(b.local_addr().unwrap()).unwrap();
    a.send(b"connected").unwrap();
    wait_for(&mut poll, &mut events, "connected udp", |e| e.token() == B);
    let mut buf = [0u8; 16];
    let (n, _) = b.recv_from(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"connected");
}

// ------------------------------------------------------------------ Unix sockets and pipes

fn unix_stream_events() {
    const LISTENER: Token = Token(0);
    const SERVER: Token = Token(1);
    let path = tmp_path("stream.sock");
    let _ = std::fs::remove_file(&path);
    let mut poll = Poll::new().unwrap();
    let mut l = UnixListener::bind(&path).unwrap();
    poll.registry().register(&mut l, LISTENER, Interest::READABLE).unwrap();
    let mut c = UnixStream::connect(&path).unwrap();
    let mut events = Events::with_capacity(8);
    wait_for(&mut poll, &mut events, "unix accept", |e| e.token() == LISTENER);
    let (mut s, _) = l.accept().unwrap();
    poll.registry().register(&mut s, SERVER, Interest::READABLE).unwrap();
    // The client may still be connecting; retry WouldBlock.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match c.write(b"unix-mio") {
            Ok(8) => break,
            Ok(n) => panic!("short write {n}"),
            Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(5))
            }
            Err(e) => panic!("write: {e}"),
        }
    }
    wait_for(&mut poll, &mut events, "unix readable", |e| e.token() == SERVER);
    let mut b = [0u8; 8];
    s.read_exact(&mut b).unwrap();
    assert_eq!(&b, b"unix-mio");
    std::fs::remove_file(&path).unwrap();
}

fn unix_pair_and_datagram() {
    const B: Token = Token(1);
    const DB: Token = Token(2);
    let mut poll = Poll::new().unwrap();
    let (mut a, mut b) = UnixStream::pair().unwrap();
    poll.registry().register(&mut b, B, Interest::READABLE).unwrap();
    assert!(would_block(b.read(&mut [0u8; 4])));
    a.write_all(b"pair").unwrap();
    let mut events = Events::with_capacity(8);
    wait_for(&mut poll, &mut events, "pair readable", |e| e.token() == B);
    let mut buf = [0u8; 4];
    b.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"pair");

    let (da, mut db) = UnixDatagram::pair().unwrap();
    poll.registry().register(&mut db, DB, Interest::READABLE).unwrap();
    da.send(b"dgram").unwrap();
    wait_for(&mut poll, &mut events, "datagram readable", |e| e.token() == DB);
    let n = db.recv(&mut [0u8; 8]).unwrap();
    assert_eq!(n, 5);
}

fn pipe_1mib() {
    const TX: Token = Token(1);
    const RX: Token = Token(2);
    let mut poll = Poll::new().unwrap();
    let (mut tx, mut rx) = mio::unix::pipe::new().unwrap();
    poll.registry().register(&mut tx, TX, Interest::WRITABLE).unwrap();
    poll.registry().register(&mut rx, RX, Interest::READABLE).unwrap();
    let data: Vec<u8> = (0..(1u32 << 20)).map(|i| (i % 251) as u8).collect();
    let (mut sent, mut got) = (0, Vec::with_capacity(data.len()));
    let mut events = Events::with_capacity(8);
    let mut buf = vec![0u8; 16384];
    let deadline = Instant::now() + Duration::from_secs(20);
    while got.len() < data.len() {
        assert!(Instant::now() < deadline, "pipe moved {} bytes", got.len());
        poll.poll(&mut events, Some(Duration::from_millis(500))).unwrap();
        for e in &events {
            if e.token() == TX {
                while sent < data.len() {
                    match tx.write(&data[sent..]) {
                        Ok(n) => sent += n,
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) => panic!("pipe write: {e}"),
                    }
                }
                if sent == data.len() {
                    poll.registry().deregister(&mut tx).unwrap();
                }
            }
            if e.token() == RX {
                loop {
                    match rx.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => got.extend_from_slice(&buf[..n]),
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) => panic!("pipe read: {e}"),
                    }
                }
            }
        }
    }
    assert!(got == data, "pipe bytes differ");
}

fn source_fd() {
    const T: Token = Token(3);
    let mut poll = Poll::new().unwrap();
    let (a, mut b) = std::os::unix::net::UnixStream::pair().unwrap();
    a.set_nonblocking(true).unwrap();
    let fd = a.as_raw_fd();
    poll.registry().register(&mut SourceFd(&fd), T, Interest::READABLE).unwrap();
    b.write_all(b"fd").unwrap();
    let mut events = Events::with_capacity(8);
    wait_for(&mut poll, &mut events, "SourceFd readable", |e| e.token() == T);
    poll.registry().deregister(&mut SourceFd(&fd)).unwrap();
}

/// Registering from another thread while the poller sits in poll() must take effect
/// without waiting for the timeout (the poll selector wakes itself to rebuild its set).
fn register_from_other_thread() {
    const T: Token = Token(9);
    let mut poll = Poll::new().unwrap();
    let registry = poll.registry().try_clone().unwrap();
    let a = std::net::UdpSocket::bind(local()).unwrap();
    let b = std::net::UdpSocket::bind(local()).unwrap();
    b.send_to(b"ready", a.local_addr().unwrap()).unwrap();
    let mut sock = UdpSocket::from_std(a);
    let started = Arc::new(AtomicBool::new(false));
    let s2 = started.clone();
    let t = thread::spawn(move || {
        while !s2.load(Ordering::SeqCst) {
            thread::yield_now();
        }
        thread::sleep(Duration::from_millis(100));
        registry.register(&mut sock, T, Interest::READABLE).unwrap();
        sock
    });
    started.store(true, Ordering::SeqCst);
    let mut events = Events::with_capacity(8);
    let start = Instant::now();
    loop {
        poll.poll(&mut events, Some(Duration::from_secs(10))).unwrap();
        if events.iter().any(|e| e.token() == T) {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "no event");
    }
    let e = start.elapsed();
    println!("event {e:?} after poll() started");
    assert!(e < Duration::from_secs(3), "registration waited for the timeout: {e:?}");
    let sock = t.join().unwrap();
    let mut buf = [0u8; 8];
    let (n, _) = sock.recv_from(&mut buf).unwrap();
    assert_eq!(&buf[..n], b"ready");
}

unsafe extern "C" {
    fn fcntl(fd: i32, cmd: i32, ...) -> i32;
}

/// Every fd mio creates must be non-blocking and close-on-exec. On BB10 this is what the
/// mio patch fixes for `socket()` and `socketpair()`.
fn fd_flags_cloexec_nonblock() {
    let check = |what: &str, fd: i32| {
        let fd_flags = unsafe { fcntl(fd, 1 /* F_GETFD */) };
        let fl_flags = unsafe { fcntl(fd, 3 /* F_GETFL */) };
        println!("{what:<18} fd {fd:>2} FD_CLOEXEC={} O_NONBLOCK={}", fd_flags & 1, (fl_flags & 0o200 != 0) as i32);
        assert!(fd_flags >= 0 && fd_flags & 1 != 0, "{what}: FD_CLOEXEC missing");
        assert!(fl_flags >= 0 && fl_flags & 0o200 != 0, "{what}: O_NONBLOCK missing");
    };
    let l = TcpListener::bind(local()).unwrap();
    check("TcpListener", l.as_raw_fd());
    let c = TcpStream::connect(l.local_addr().unwrap()).unwrap();
    check("TcpStream connect", c.as_raw_fd());
    let deadline = Instant::now() + Duration::from_secs(5);
    let s = loop {
        match l.accept() {
            Ok((s, _)) => break s,
            Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(5))
            }
            Err(e) => panic!("accept: {e}"),
        }
    };
    check("TcpStream accept", s.as_raw_fd());
    let u = UdpSocket::bind(local()).unwrap();
    check("UdpSocket", u.as_raw_fd());
    let (pa, pb) = UnixStream::pair().unwrap();
    check("UnixStream pair a", pa.as_raw_fd());
    check("UnixStream pair b", pb.as_raw_fd());
    let (da, _db) = UnixDatagram::pair().unwrap();
    check("UnixDatagram pair", da.as_raw_fd());
    let path = tmp_path("flags.sock");
    let _ = std::fs::remove_file(&path);
    let ul = UnixListener::bind(&path).unwrap();
    check("UnixListener", ul.as_raw_fd());
    let (tx, rx) = mio::unix::pipe::new().unwrap();
    check("pipe tx", tx.as_raw_fd());
    check("pipe rx", rx.as_raw_fd());
    std::fs::remove_file(&path).unwrap();
}
