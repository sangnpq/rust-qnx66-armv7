//! Runtime tests for `ring` 0.17 + `rustls` 0.23 + `tokio-rustls` 0.26 on BB10.3.3 (Q10).
//!
//! ring is patched for BB10 (`patches/crates/ring-0.17.14.patch`): its ARM assembly is
//! built for nto, and `SystemRandom` uses getrandom (`/dev/urandom`). Known-answer tests
//! use RFC / NIST vectors, so a miscompiled asm or C path fails here, not only in a handshake.
//! Certificates come from `certs/gen.sh` (test-only keys).
//! Each test runs in its own child process (`--run <name>`); exit 77 = skipped.
//! Usage: `tls-tests [filter] | --list | --run <name>`.

use std::io::{Read, Write};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ring::{aead, agreement, digest, hkdf, hmac, pbkdf2, rand, signature};
use rustls::crypto::ring as rprov;
use rustls::crypto::CryptoProvider;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::server::WebPkiClientVerifier;
use rustls::{ClientConfig, ClientConnection, Connection, HandshakeKind, RootCertStore, ServerConfig, ServerConnection};

type TestFn = fn();

const TESTS: &[(&str, TestFn)] = &[
    ("ring_digest_hmac_hkdf_pbkdf2", ring_digest_hmac_hkdf_pbkdf2),
    ("ring_aead_vectors", ring_aead_vectors),
    ("ring_rand", ring_rand),
    ("ring_ed25519_vector", ring_ed25519_vector),
    ("ring_ecdsa_rsa_x25519", ring_ecdsa_rsa_x25519),
    ("ring_throughput", ring_throughput),
    ("ring_neon_matches_nohw", ring_neon_matches_nohw),
    ("ring_neon_threads", ring_neon_threads),
    ("tls13_all_suites_and_groups", tls13_all_suites_and_groups),
    ("tls12_ecdsa_and_rsa", tls12_ecdsa_and_rsa),
    ("tls_mutual_auth", tls_mutual_auth),
    ("tls_resumption", tls_resumption),
    ("tls_rejects_bad_peers", tls_rejects_bad_peers),
    ("tls_bulk_data", tls_bulk_data),
    ("tokio_rustls_tcp_echo", tokio_rustls_tcp_echo),
    ("tokio_rustls_internet", tokio_rustls_internet),
];

const SKIP: i32 = 77;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--run") => {
            let name = args.get(2).expect("--run needs a test name");
            let (_, f) = TESTS.iter().find(|(n, _)| n == name).expect("unknown test");
            f();
        }
        Some("--list") => TESTS.iter().for_each(|(n, _)| println!("{n}")),
        // Helpers for ring_neon_matches_nohw, run in a child with or without RING_BB10_NEON=0.
        Some("--fingerprint") => println!("{}", fingerprint()),
        Some("--aes-mibs") => println!("{:.1}", aes_gcm_mibs()),
        filter => run_all(filter),
    }
}

fn run_all(filter: Option<&str>) {
    let exe = std::env::current_exe().expect("current_exe");
    let (mut pass, mut fail, mut skip) = (0, 0, 0);
    for (name, _) in TESTS {
        if filter.is_some_and(|f| !name.contains(f)) {
            continue;
        }
        let start = Instant::now();
        let mut child = std::process::Command::new(&exe)
            .args(["--run", name])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn test");
        let deadline = start + Duration::from_secs(120);
        let status = loop {
            if let Some(st) = child.try_wait().unwrap() {
                break Some(st);
            }
            if Instant::now() > deadline {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let out = child.wait_with_output().unwrap();
        let verdict = match status {
            Some(s) if s.success() => { pass += 1; "PASS" }
            Some(s) if s.code() == Some(SKIP) => { skip += 1; "SKIP" }
            _ => { fail += 1; "FAIL" }
        };
        println!("{verdict} {name} ({} ms)", start.elapsed().as_millis());
        match status {
            None => println!("    timed out"),
            Some(st) if verdict == "FAIL" => println!("    {st}"),
            _ => {}
        }
        let text = String::from_utf8_lossy(&out.stdout) + String::from_utf8_lossy(&out.stderr);
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            println!("    {line}");
        }
    }
    println!("tls-tests: {pass} passed, {fail} failed, {skip} skipped");
    std::process::exit(if fail == 0 { 0 } else { 1 });
}

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

// ------------------------------------------------------------------ PKI

const CA: &str = include_str!("../certs/ca.pem");
const OTHER_CA: &str = include_str!("../certs/other-ca.pem");
const SERVER_EC: &str = include_str!("../certs/server-ec.pem");
const SERVER_EC_KEY: &str = include_str!("../certs/server-ec.key");
const SERVER_RSA: &str = include_str!("../certs/server-rsa.pem");
const SERVER_RSA_KEY: &str = include_str!("../certs/server-rsa.key");
const CLIENT: &str = include_str!("../certs/client.pem");
const CLIENT_KEY: &str = include_str!("../certs/client.key");

fn certs(pem: &str) -> Vec<CertificateDer<'static>> {
    CertificateDer::pem_slice_iter(pem.as_bytes()).map(Result::unwrap).collect()
}

fn key(pem: &str) -> PrivateKeyDer<'static> {
    PrivateKeyDer::from_pem_slice(pem.as_bytes()).unwrap()
}

fn roots(pem: &str) -> Arc<RootCertStore> {
    let mut r = RootCertStore::empty();
    for c in certs(pem) {
        r.add(c).unwrap();
    }
    Arc::new(r)
}

/// The ring provider on purpose: it is what this module ports. rustls deprecates it only
/// because it lacks post-quantum key exchange (aws-lc-rs has it, but does not build for BB10).
#[allow(deprecated)]
fn provider() -> CryptoProvider {
    rprov::default_provider()
}

fn client_cfg(p: CryptoProvider, versions: &[&'static rustls::SupportedProtocolVersion], ca: &str) -> ClientConfig {
    ClientConfig::builder_with_provider(Arc::new(p))
        .with_protocol_versions(versions)
        .unwrap()
        .with_root_certificates(roots(ca))
        .with_no_client_auth()
}

fn server_cfg(p: CryptoProvider, versions: &[&'static rustls::SupportedProtocolVersion], cert: &str, k: &str) -> ServerConfig {
    ServerConfig::builder_with_provider(Arc::new(p))
        .with_protocol_versions(versions)
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(certs(cert), key(k))
        .unwrap()
}

const TLS13: &[&rustls::SupportedProtocolVersion] = &[&rustls::version::TLS13];
const TLS12: &[&rustls::SupportedProtocolVersion] = &[&rustls::version::TLS12];

// ------------------------------------------------------------------ in-memory TLS

/// Move all pending TLS records from `from` to `to`. Returns the bytes moved.
fn move_tls(from: &mut Connection, to: &mut Connection) -> Result<usize, rustls::Error> {
    let mut buf = Vec::new();
    while from.wants_write() {
        from.write_tls(&mut buf).unwrap();
    }
    let mut rd = &buf[..];
    while !rd.is_empty() {
        to.read_tls(&mut rd).unwrap();
        to.process_new_packets()?;
    }
    Ok(buf.len())
}

/// Run the handshake to completion. Errors on either side are returned.
fn handshake(c: &mut Connection, s: &mut Connection) -> Result<(), rustls::Error> {
    for _ in 0..20 {
        let moved = move_tls(c, s)? + move_tls(s, c)?;
        if !c.is_handshaking() && !s.is_handshaking() && moved == 0 {
            return Ok(());
        }
    }
    panic!("handshake did not finish in 20 rounds");
}

fn pair(cc: Arc<ClientConfig>, sc: Arc<ServerConfig>) -> (Connection, Connection) {
    let c = ClientConnection::new(cc, ServerName::try_from("localhost").unwrap()).unwrap();
    let s = ServerConnection::new(sc).unwrap();
    (Connection::Client(c), Connection::Server(s))
}

/// Send `data` from `a` to `b` over the connection and return what `b` read.
fn send(a: &mut Connection, b: &mut Connection, data: &[u8]) -> Vec<u8> {
    let mut got = Vec::new();
    let mut buf = vec![0u8; 65536];
    // Small pieces: rustls caps the received-but-unread plaintext (16 KiB by default).
    for chunk in data.chunks(8 * 1024) {
        a.writer().write_all(chunk).unwrap();
        move_tls(a, b).unwrap();
        loop {
            match b.reader().read(&mut buf) {
                Ok(0) => break,
                Ok(n) => got.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) => panic!("{e}"),
            }
        }
    }
    got
}

fn connect_and_echo(cc: Arc<ClientConfig>, sc: Arc<ServerConfig>) -> (Connection, Connection) {
    let (mut c, mut s) = pair(cc, sc);
    handshake(&mut c, &mut s).unwrap();
    assert_eq!(send(&mut c, &mut s, b"ping from client"), b"ping from client");
    assert_eq!(send(&mut s, &mut c, b"pong from server"), b"pong from server");
    (c, s)
}

// ------------------------------------------------------------------ ring known answers

fn ring_digest_hmac_hkdf_pbkdf2() {
    let d = |alg, m: &[u8]| digest::digest(alg, m).as_ref().to_vec();
    assert_eq!(d(&digest::SHA256, b"abc"), hex("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"));
    assert_eq!(
        d(&digest::SHA384, b"abc"),
        hex("cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7")
    );
    assert_eq!(
        d(&digest::SHA512, b"abc"),
        hex("ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f")
    );
    // SHA-256 of 1,000,000 'a' (FIPS 180-2), fed in uneven pieces.
    let mut ctx = digest::Context::new(&digest::SHA256);
    let a = vec![b'a'; 1_000_000];
    let mut rest = &a[..];
    for n in [1, 63, 64, 65, 4096, 12345].iter().cycle() {
        if rest.is_empty() {
            break;
        }
        let k = (*n).min(rest.len());
        ctx.update(&rest[..k]);
        rest = &rest[k..];
    }
    assert_eq!(ctx.finish().as_ref(), &hex("cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0")[..]);

    // RFC 4231 test case 2.
    let k = hmac::Key::new(hmac::HMAC_SHA256, b"Jefe");
    let tag = hmac::sign(&k, b"what do ya want for nothing?");
    assert_eq!(tag.as_ref(), &hex("5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843")[..]);
    hmac::verify(&k, b"what do ya want for nothing?", tag.as_ref()).unwrap();
    assert!(hmac::verify(&k, b"what do ya want for nothing!", tag.as_ref()).is_err());

    // RFC 5869 test case 1.
    struct Len(usize);
    impl hkdf::KeyType for Len {
        fn len(&self) -> usize {
            self.0
        }
    }
    let prk = hkdf::Salt::new(hkdf::HKDF_SHA256, &hex("000102030405060708090a0b0c")).extract(&[0x0b; 22]);
    let info = hex("f0f1f2f3f4f5f6f7f8f9");
    let mut okm = [0u8; 42];
    prk.expand(&[&info], Len(42)).unwrap().fill(&mut okm).unwrap();
    assert_eq!(
        okm.to_vec(),
        hex("3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865")
    );

    // RFC 6070 (PBKDF2-HMAC-SHA1), 1 and 4096 iterations.
    for (iter, want) in [(1, "0c60c80f961f0e71f3a9b524af6012062fe037a6"), (4096, "4b007901b765489abead49d926f721d065a429c1")] {
        let mut out = [0u8; 20];
        let t = Instant::now();
        pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA1, iter.try_into().unwrap(), b"salt", b"password", &mut out);
        assert_eq!(out.to_vec(), hex(want), "pbkdf2 {iter}");
        if iter == 4096 {
            println!("PBKDF2-HMAC-SHA1 4096 iterations: {:?}", t.elapsed());
        }
    }
}

fn ring_aead_vectors() {
    // NIST GCM test case 2: K = 0^128, IV = 0^96, P = 0^128.
    let k = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &[0; 16]).unwrap());
    let mut io = vec![0u8; 16];
    k.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key([0; 12]), aead::Aad::empty(), &mut io).unwrap();
    assert_eq!(io, hex("0388dace60b6a392f328c2b971b2fe78 ab6e47d42cec13bdf53a67b21257bddf"));

    // Round trips with AAD, odd lengths (crossing the asm block sizes), and tamper detection.
    let rng = rand::SystemRandom::new();
    for alg in [&aead::AES_128_GCM, &aead::AES_256_GCM, &aead::CHACHA20_POLY1305] {
        let mut kb = vec![0u8; alg.key_len()];
        rand::SecureRandom::fill(&rng, &mut kb).unwrap();
        let k = aead::LessSafeKey::new(aead::UnboundKey::new(alg, &kb).unwrap());
        for len in [0usize, 1, 15, 16, 17, 63, 64, 65, 255, 256, 1000, 4097, 65536 + 3] {
            let msg: Vec<u8> = (0..len).map(|i| (i * 7 + len) as u8).collect();
            let nonce = [len as u8; 12];
            let mut buf = msg.clone();
            k.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(b"hdr"), &mut buf).unwrap();
            assert_eq!(buf.len(), len + alg.tag_len());
            let mut ok = buf.clone();
            let pt = k.open_in_place(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(b"hdr"), &mut ok).unwrap();
            assert!(pt == &msg[..], "{alg:?} len {len}");
            let mut bad = buf.clone();
            bad[len / 2] ^= 1;
            assert!(k.open_in_place(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(b"hdr"), &mut bad).is_err());
            let mut bad_aad = buf.clone();
            assert!(k.open_in_place(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(b"hdX"), &mut bad_aad).is_err());
        }
    }
}

fn ring_rand() {
    let rng = rand::SystemRandom::new();
    let mut a = [0u8; 64];
    let mut b = [0u8; 64];
    rand::SecureRandom::fill(&rng, &mut a).unwrap();
    rand::SecureRandom::fill(&rng, &mut b).unwrap();
    assert_ne!(a, b);
    assert!(a.iter().any(|&x| x != 0));
    let mut big = vec![0u8; 1 << 20];
    let t = Instant::now();
    rand::SecureRandom::fill(&rng, &mut big).unwrap();
    let mut counts = [0u32; 256];
    big.iter().for_each(|&x| counts[x as usize] += 1);
    let (lo, hi) = (counts.iter().min().unwrap(), counts.iter().max().unwrap());
    println!("1 MiB from SystemRandom in {:?}, byte counts {lo}..{hi} (expected ~4096)", t.elapsed());
    assert!(*lo > 3500 && *hi < 4700);
}

fn ring_ed25519_vector() {
    // RFC 8032 section 7.1, test 1 (empty message).
    let kp = signature::Ed25519KeyPair::from_seed_and_public_key(
        &hex("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60"),
        &hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"),
    )
    .unwrap();
    let sig = kp.sign(b"");
    assert_eq!(
        sig.as_ref().to_vec(),
        hex("e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b")
    );
    let pk = signature::UnparsedPublicKey::new(&signature::ED25519, signature::KeyPair::public_key(&kp).as_ref().to_vec());
    pk.verify(b"", sig.as_ref()).unwrap();
    assert!(pk.verify(b"x", sig.as_ref()).is_err());

    // Fresh key from SystemRandom.
    let rng = rand::SystemRandom::new();
    let doc = signature::Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
    let kp = signature::Ed25519KeyPair::from_pkcs8(doc.as_ref()).unwrap();
    let pk = signature::UnparsedPublicKey::new(&signature::ED25519, signature::KeyPair::public_key(&kp).as_ref().to_vec());
    pk.verify(b"bb10", kp.sign(b"bb10").as_ref()).unwrap();
}

fn ring_ecdsa_rsa_x25519() {
    use signature::KeyPair;
    let rng = rand::SystemRandom::new();

    // ECDSA P-256 and P-384: generated keys, plus the OpenSSL-made P-256 key from certs/.
    for (sign_alg, verify_alg) in [
        (&signature::ECDSA_P256_SHA256_ASN1_SIGNING, &signature::ECDSA_P256_SHA256_ASN1),
        (&signature::ECDSA_P384_SHA384_ASN1_SIGNING, &signature::ECDSA_P384_SHA384_ASN1),
    ] {
        let doc = signature::EcdsaKeyPair::generate_pkcs8(sign_alg, &rng).unwrap();
        let kp = signature::EcdsaKeyPair::from_pkcs8(sign_alg, doc.as_ref(), &rng).unwrap();
        let sig = kp.sign(&rng, b"msg").unwrap();
        let pk = signature::UnparsedPublicKey::new(verify_alg, kp.public_key().as_ref());
        pk.verify(b"msg", sig.as_ref()).unwrap();
        assert!(pk.verify(b"msG", sig.as_ref()).is_err());
    }
    let der = key(SERVER_EC_KEY);
    let kp = signature::EcdsaKeyPair::from_pkcs8(&signature::ECDSA_P256_SHA256_ASN1_SIGNING, der.secret_der(), &rng).unwrap();
    let sig = kp.sign(&rng, b"openssl key").unwrap();
    signature::UnparsedPublicKey::new(&signature::ECDSA_P256_SHA256_ASN1, kp.public_key().as_ref())
        .verify(b"openssl key", sig.as_ref())
        .unwrap();

    // RSA 2048 (OpenSSL key): PKCS#1 v1.5 and PSS.
    let der = key(SERVER_RSA_KEY);
    let kp = signature::RsaKeyPair::from_pkcs8(der.secret_der()).unwrap();
    assert_eq!(kp.public().modulus_len(), 256);
    for (sign_alg, verify_alg) in [
        (&signature::RSA_PKCS1_SHA256 as &dyn signature::RsaEncoding, &signature::RSA_PKCS1_2048_8192_SHA256),
        (&signature::RSA_PSS_SHA256, &signature::RSA_PSS_2048_8192_SHA256),
    ] {
        let mut sig = vec![0u8; kp.public().modulus_len()];
        let t = Instant::now();
        kp.sign(sign_alg, &rng, b"rsa", &mut sig).unwrap();
        let ts = t.elapsed();
        let pk = signature::UnparsedPublicKey::new(verify_alg, kp.public().as_ref());
        let t = Instant::now();
        pk.verify(b"rsa", &sig).unwrap();
        println!("RSA-2048 {verify_alg:?}: sign {ts:?}, verify {:?}", t.elapsed());
        assert!(pk.verify(b"rsA", &sig).is_err());
    }

    // X25519 and P-256 ECDH: both sides derive the same secret.
    for alg in [&agreement::X25519, &agreement::ECDH_P256, &agreement::ECDH_P384] {
        let a = agreement::EphemeralPrivateKey::generate(alg, &rng).unwrap();
        let b = agreement::EphemeralPrivateKey::generate(alg, &rng).unwrap();
        let (pa, pb) = (a.compute_public_key().unwrap(), b.compute_public_key().unwrap());
        let sa = agreement::agree_ephemeral(a, &agreement::UnparsedPublicKey::new(alg, pb.as_ref()), |s| s.to_vec()).unwrap();
        let sb = agreement::agree_ephemeral(b, &agreement::UnparsedPublicKey::new(alg, pa.as_ref()), |s| s.to_vec()).unwrap();
        assert_eq!(sa, sb, "{alg:?}");
    }
}

fn ring_throughput() {
    let data = vec![0x5au8; 1 << 20];
    let mbps = |n: usize, t: Duration| n as f64 / (1 << 20) as f64 / t.as_secs_f64();
    let t = Instant::now();
    for _ in 0..8 {
        std::hint::black_box(digest::digest(&digest::SHA256, &data));
    }
    println!("SHA-256           {:6.1} MiB/s", mbps(8 << 20, t.elapsed()));
    for alg in [&aead::AES_128_GCM, &aead::CHACHA20_POLY1305] {
        let k = aead::LessSafeKey::new(aead::UnboundKey::new(alg, &vec![1u8; alg.key_len()]).unwrap());
        let t = Instant::now();
        for i in 0..8u8 {
            let mut buf = data.clone();
            k.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key([i; 12]), aead::Aad::empty(), &mut buf).unwrap();
            std::hint::black_box(&buf);
        }
        println!("{:17} {:6.1} MiB/s", format!("{alg:?}"), mbps(8 << 20, t.elapsed()));
    }
}

/// SHA-256 over the outputs of every NEON-capable primitive (AES-GCM, ChaCha20-Poly1305,
/// SHA-2) at many lengths, with fixed keys. Equal on the NEON and the non-NEON paths.
fn fingerprint() -> String {
    let mut all = digest::Context::new(&digest::SHA256);
    let lens: Vec<usize> = (0..300).chain([511, 512, 513, 1023, 4096, 4097, 65535, 65536, 100_003]).collect();
    for alg in [&aead::AES_128_GCM, &aead::AES_256_GCM, &aead::CHACHA20_POLY1305] {
        let kb: Vec<u8> = (0..alg.key_len() as u8).map(|i| i.wrapping_mul(37) ^ 0xa5).collect();
        let k = aead::LessSafeKey::new(aead::UnboundKey::new(alg, &kb).unwrap());
        for &len in &lens {
            let mut buf: Vec<u8> = (0..len).map(|i| (i * 131 + len) as u8).collect();
            let nonce = [(len % 251) as u8; 12];
            k.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key(nonce), aead::Aad::from(&buf[..len.min(13)].to_vec()), &mut buf)
                .unwrap();
            all.update(&buf);
        }
    }
    for alg in [&digest::SHA256, &digest::SHA384, &digest::SHA512] {
        for &len in &lens {
            let m: Vec<u8> = (0..len).map(|i| (i * 7 + 3) as u8).collect();
            all.update(digest::digest(alg, &m).as_ref());
        }
    }
    all.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn aes_gcm_mibs() -> f64 {
    let k = aead::LessSafeKey::new(aead::UnboundKey::new(&aead::AES_128_GCM, &[7; 16]).unwrap());
    let mut buf = vec![0u8; 1 << 20];
    let t = Instant::now();
    for i in 0..4u8 {
        buf.truncate(1 << 20);
        k.seal_in_place_append_tag(aead::Nonce::assume_unique_for_key([i; 12]), aead::Aad::empty(), &mut buf).unwrap();
    }
    4.0 / t.elapsed().as_secs_f64()
}

fn child_output(arg: &str, neon_off: bool) -> String {
    let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
    cmd.arg(arg);
    if neon_off {
        cmd.env("RING_BB10_NEON", "0");
    } else {
        cmd.env_remove("RING_BB10_NEON");
    }
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "{arg}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim().to_string()
}

/// The NEON paths (enabled by ring's BB10 syspage detection) give the same bytes as the
/// portable paths, and are actually taken: AES-GCM is much faster with NEON.
fn ring_neon_matches_nohw() {
    let (neon, nohw) = (child_output("--fingerprint", false), child_output("--fingerprint", true));
    println!("fingerprint NEON {neon}\nfingerprint nohw {nohw}");
    assert_eq!(neon, nohw);
    let fast: f64 = child_output("--aes-mibs", false).parse().unwrap();
    let slow: f64 = child_output("--aes-mibs", true).parse().unwrap();
    println!("AES-128-GCM: NEON {fast:.1} MiB/s, RING_BB10_NEON=0 {slow:.1} MiB/s ({:.1}x)", fast / slow);
    assert!(fast > slow * 2.0, "NEON path not taken? {fast} vs {slow}");
}

/// NEON registers survive context switches: 8 crypto threads and 4 VFP (f64) threads on
/// 2 cores, each crypto result checked against a single-threaded reference.
fn ring_neon_threads() {
    let reference = fingerprint();
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let vfp: Vec<_> = (0..4)
        .map(|t| {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut x = 1.0f64 + t as f64;
                let mut n = 0u64;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    for _ in 0..1000 {
                        x = (x * 1.000001 + 0.5).sqrt() + 0.25;
                    }
                    n += 1;
                    std::thread::yield_now();
                }
                assert!(x.is_finite() && x > 1.0 && x < 3.0, "VFP state corrupted: {x}");
                n
            })
        })
        .collect();
    let t = Instant::now();
    let crypto: Vec<_> = (0..8)
        .map(|_| {
            let reference = reference.clone();
            std::thread::spawn(move || {
                for round in 0..3 {
                    assert_eq!(fingerprint(), reference, "round {round}");
                }
            })
        })
        .collect();
    for h in crypto {
        h.join().unwrap();
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let vfp_rounds: u64 = vfp.into_iter().map(|h| h.join().unwrap()).sum();
    println!("8 threads x 3 fingerprints matched in {:?}; {vfp_rounds} VFP rounds alongside", t.elapsed());
}

// ------------------------------------------------------------------ rustls

fn tls13_all_suites_and_groups() {
    use rustls::crypto::ring::{cipher_suite as cs, kx_group as kx};
    for suite in [cs::TLS13_AES_128_GCM_SHA256, cs::TLS13_AES_256_GCM_SHA384, cs::TLS13_CHACHA20_POLY1305_SHA256] {
        for group in [kx::X25519, kx::SECP256R1, kx::SECP384R1] {
            let p = CryptoProvider { cipher_suites: vec![suite], kx_groups: vec![group], ..provider() };
            let cc = Arc::new(client_cfg(p.clone(), TLS13, CA));
            let sc = Arc::new(server_cfg(p, TLS13, SERVER_EC, SERVER_EC_KEY));
            let t = Instant::now();
            let (c, _s) = connect_and_echo(cc, sc);
            assert_eq!(c.protocol_version(), Some(rustls::ProtocolVersion::TLSv1_3));
            assert_eq!(c.negotiated_cipher_suite().unwrap().suite(), suite.suite());
            assert_eq!(c.negotiated_key_exchange_group().unwrap().name(), group.name());
            println!("TLS1.3 {:?} / {:?}: {:?}", suite.suite(), group.name(), t.elapsed());
        }
    }
    // RSA server certificate over TLS 1.3 (RSA-PSS signatures).
    let (c, _) = connect_and_echo(
        Arc::new(client_cfg(provider(), TLS13, CA)),
        Arc::new(server_cfg(provider(), TLS13, SERVER_RSA, SERVER_RSA_KEY)),
    );
    assert_eq!(c.protocol_version(), Some(rustls::ProtocolVersion::TLSv1_3));
}

fn tls12_ecdsa_and_rsa() {
    use rustls::crypto::ring::cipher_suite as cs;
    let cases = [
        (cs::TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256, "ec"),
        (cs::TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384, "ec"),
        (cs::TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256, "ec"),
        (cs::TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256, "rsa"),
        (cs::TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384, "rsa"),
        (cs::TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256, "rsa"),
    ];
    for (suite, kind) in cases {
        let p = CryptoProvider { cipher_suites: vec![suite], ..provider() };
        let (cert, k) = if kind == "ec" { (SERVER_EC, SERVER_EC_KEY) } else { (SERVER_RSA, SERVER_RSA_KEY) };
        let (c, _) = connect_and_echo(Arc::new(client_cfg(p.clone(), TLS12, CA)), Arc::new(server_cfg(p, TLS12, cert, k)));
        assert_eq!(c.protocol_version(), Some(rustls::ProtocolVersion::TLSv1_2));
        assert_eq!(c.negotiated_cipher_suite().unwrap().suite(), suite.suite());
        println!("TLS1.2 {:?}", suite.suite());
    }
}

fn mtls_server(p: CryptoProvider, versions: &[&'static rustls::SupportedProtocolVersion]) -> Arc<ServerConfig> {
    let verifier = WebPkiClientVerifier::builder_with_provider(roots(CA), Arc::new(p.clone())).build().unwrap();
    Arc::new(
        ServerConfig::builder_with_provider(Arc::new(p))
            .with_protocol_versions(versions)
            .unwrap()
            .with_client_cert_verifier(verifier)
            .with_single_cert(certs(SERVER_EC), key(SERVER_EC_KEY))
            .unwrap(),
    )
}

fn tls_mutual_auth() {
    for versions in [TLS13, TLS12] {
        let sc = mtls_server(provider(), versions);
        let cc = ClientConfig::builder_with_provider(Arc::new(provider()))
            .with_protocol_versions(versions)
            .unwrap()
            .with_root_certificates(roots(CA))
            .with_client_auth_cert(certs(CLIENT), key(CLIENT_KEY))
            .unwrap();
        let (_, s) = connect_and_echo(Arc::new(cc), sc.clone());
        let peer = s.peer_certificates().expect("server saw no client certificate");
        assert_eq!(peer[0].as_ref(), certs(CLIENT)[0].as_ref());

        // A client without a certificate is refused.
        let (mut c, mut s) = pair(Arc::new(client_cfg(provider(), versions, CA)), sc);
        let e = handshake(&mut c, &mut s).unwrap_err();
        println!("{:?} without client cert: {e}", versions[0].version);
    }
}

fn tls_resumption() {
    // Stateful (session cache) and stateless (ring Ticketer) resumption, TLS 1.3 and 1.2.
    for versions in [TLS13, TLS12] {
        for tickets in [false, true] {
            let mut sc = server_cfg(provider(), versions, SERVER_EC, SERVER_EC_KEY);
            if tickets {
                sc.ticketer = rprov::Ticketer::new().unwrap();
            }
            let sc = Arc::new(sc);
            let cc = Arc::new(client_cfg(provider(), versions, CA));
            let (mut c, mut s) = connect_and_echo(cc.clone(), sc.clone());
            move_tls(&mut s, &mut c).unwrap(); // deliver TLS 1.3 NewSessionTicket
            assert_eq!(c.handshake_kind(), Some(HandshakeKind::Full));
            let (c2, _) = connect_and_echo(cc, sc);
            println!("{:?} tickets={tickets}: second handshake {:?}", versions[0].version, c2.handshake_kind());
            assert_eq!(c2.handshake_kind(), Some(HandshakeKind::Resumed));
        }
    }
}

fn tls_rejects_bad_peers() {
    let sc = Arc::new(server_cfg(provider(), TLS13, SERVER_EC, SERVER_EC_KEY));

    // Root the client does not trust.
    let (mut c, mut s) = pair(Arc::new(client_cfg(provider(), TLS13, OTHER_CA)), sc.clone());
    let e = handshake(&mut c, &mut s).unwrap_err();
    println!("untrusted root: {e}");
    assert!(matches!(e, rustls::Error::InvalidCertificate(_)), "{e:?}");

    // Wrong host name.
    let c = ClientConnection::new(Arc::new(client_cfg(provider(), TLS13, CA)), ServerName::try_from("example.org").unwrap()).unwrap();
    let (mut c, mut s) = (Connection::Client(c), Connection::Server(ServerConnection::new(sc.clone()).unwrap()));
    let e = handshake(&mut c, &mut s).unwrap_err();
    println!("wrong name: {e}");
    assert!(matches!(e, rustls::Error::InvalidCertificate(_)), "{e:?}");

    // IP address SAN works.
    let c = ClientConnection::new(Arc::new(client_cfg(provider(), TLS13, CA)), ServerName::try_from("127.0.0.1").unwrap()).unwrap();
    let (mut c, mut s) = (Connection::Client(c), Connection::Server(ServerConnection::new(sc.clone()).unwrap()));
    handshake(&mut c, &mut s).unwrap();

    // No common protocol version.
    let (mut c, mut s) = pair(Arc::new(client_cfg(provider(), TLS12, CA)), sc.clone());
    let e = handshake(&mut c, &mut s).unwrap_err();
    println!("TLS1.2 client vs TLS1.3-only server: {e}");

    // A flipped bit in a record is detected after the handshake.
    let (mut c, mut s) = pair(Arc::new(client_cfg(provider(), TLS13, CA)), sc);
    handshake(&mut c, &mut s).unwrap();
    c.writer().write_all(b"secret").unwrap();
    let mut rec = Vec::new();
    while c.wants_write() {
        c.write_tls(&mut rec).unwrap();
    }
    let last = rec.len() - 1;
    rec[last] ^= 0x80;
    s.read_tls(&mut &rec[..]).unwrap();
    let e = s.process_new_packets().unwrap_err();
    println!("tampered record: {e}");
    assert!(matches!(e, rustls::Error::DecryptError), "{e:?}");
}

fn tls_bulk_data() {
    let (mut c, mut s) = pair(
        Arc::new(client_cfg(provider(), TLS13, CA)),
        Arc::new(server_cfg(provider(), TLS13, SERVER_EC, SERVER_EC_KEY)),
    );
    handshake(&mut c, &mut s).unwrap();
    let data: Vec<u8> = (0..4u32 << 20).map(|i| (i ^ (i >> 9)) as u8).collect();
    let t = Instant::now();
    let got = send(&mut c, &mut s, &data);
    let e = t.elapsed();
    assert!(got == data);
    println!(
        "4 MiB through TLS 1.3 ({:?}) in memory: {:?} = {:.1} MiB/s",
        c.negotiated_cipher_suite().unwrap().suite(),
        e,
        4.0 / e.as_secs_f64()
    );
}

// ------------------------------------------------------------------ tokio-rustls

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread().worker_threads(4).enable_all().build().unwrap()
}

fn tokio_rustls_tcp_echo() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    rt().block_on(async {
        let acceptor = tokio_rustls::TlsAcceptor::from(mtls_server(provider(), TLS13));
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let (tcp, _) = l.accept().await.unwrap();
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    let tls = acceptor.accept(tcp).await.unwrap();
                    let (mut r, mut w) = tokio::io::split(tls);
                    tokio::io::copy(&mut r, &mut w).await.unwrap();
                    w.shutdown().await.unwrap();
                });
            }
        });
        let cc = ClientConfig::builder_with_provider(Arc::new(provider()))
            .with_protocol_versions(TLS13)
            .unwrap()
            .with_root_certificates(roots(CA))
            .with_client_auth_cert(certs(CLIENT), key(CLIENT_KEY))
            .unwrap();
        let connector = tokio_rustls::TlsConnector::from(Arc::new(cc));
        let t = Instant::now();
        let mut set = tokio::task::JoinSet::new();
        for i in 0..20u32 {
            let connector = connector.clone();
            set.spawn(async move {
                let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
                let tls = connector.connect(ServerName::try_from("localhost").unwrap(), tcp).await.unwrap();
                let (mut r, mut w) = tokio::io::split(tls);
                let data: Vec<u8> = (0..65536u32).map(|j| ((i * 31 + j) % 253) as u8).collect();
                let d2 = data.clone();
                let wr = tokio::spawn(async move {
                    w.write_all(&d2).await.unwrap();
                    w.shutdown().await.unwrap();
                });
                let mut got = Vec::new();
                r.read_to_end(&mut got).await.unwrap();
                wr.await.unwrap();
                assert!(got == data, "client {i}");
            });
        }
        while let Some(r) = set.join_next().await {
            r.unwrap();
        }
        println!("20 mutual-TLS clients x 64 KiB echoed over TCP in {:?}", t.elapsed());
    });
}

/// Real server with the Mozilla roots (webpki-roots). Skipped when the Q10 has no route out.
fn tokio_rustls_internet() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    rt().block_on(async {
        let host = "example.com";
        let tcp = match tokio::time::timeout(Duration::from_secs(8), tokio::net::TcpStream::connect((host, 443))).await {
            Ok(Ok(t)) => t,
            other => {
                println!("no network to {host}:443 ({other:?}); skipped");
                std::process::exit(SKIP);
            }
        };
        let mut r = RootCertStore::empty();
        r.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let cc = ClientConfig::builder_with_provider(Arc::new(provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_root_certificates(r)
            .with_no_client_auth();
        let mut tls = tokio_rustls::TlsConnector::from(Arc::new(cc))
            .connect(ServerName::try_from(host).unwrap(), tcp)
            .await
            .unwrap();
        tls.write_all(format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").as_bytes()).await.unwrap();
        let mut resp = Vec::new();
        let _ = tls.read_to_end(&mut resp).await; // some servers close without close_notify
        let (_, conn) = tls.get_ref();
        let head = String::from_utf8_lossy(&resp[..resp.len().min(64)]).lines().next().unwrap_or("").to_string();
        println!("{host}: {:?} {:?}, {} bytes, \"{head}\"", conn.protocol_version(), conn.negotiated_cipher_suite().map(|s| s.suite()), resp.len());
        assert!(head.starts_with("HTTP/1.1 "), "{head}");
    });
}
