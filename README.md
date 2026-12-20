# rust-std-bb10

Standalone module that builds a Rust `std` executable for BlackBerry BB10.3.3 and runs it on a Q10. Use this folder to produce a helper binary, then start that binary from `Zalo10Headless`.

The smoke program prints one line and exits:

```text
rust-std-bb10: ok
```

Design details live in `DESIGN.md`. `Zalo10Headless` stays a C++ `bb::Application`. This module supplies the Rust `std` helper that Headless launches, the same way Phone Sync launches `phonesync/sync2`.

## Requirements

| Piece | Value |
| --- | --- |
| Device | BlackBerry Q10, BB10 10.3.3, QNX, ARM EABI5, soft-float |
| Rust | nightly with `rust-src` (this tree was checked with `rustc 1.103.0-nightly (f80689d74 2026-12-18)`) |
| C driver | `bb10-cc` (NDK 10.3.1) |
| Docker image | `ghcr.io/xiazy/blackberry10-toolchain` when host `bb10-cc` is missing |
| Target file | `targets/armv7-unknown-nto-bb10.json` |
| Headless tree | `Zalo10/`, `Zalo10Headless/`, and `zalo10-build/` next to each other |

Install the nightly toolchain and sources:

```bash
rustup toolchain install nightly
rustup component add rust-src --toolchain nightly
```

Pin that nightly for a given build. Custom target JSON is unstable across rustc versions.

`scripts/bb10-linker.sh` calls host `bb10-cc` when it is on `PATH`. Otherwise it runs `bb10-cc` through Docker:

```bash
docker pull ghcr.io/xiazy/blackberry10-toolchain
```

Run every `cargo` command from this module root so `.cargo/config.toml` is picked up.

## Rebuild the sample

From the module root:

```bash
bash scripts/build-sample.sh
```

That script:

1. Runs `scripts/prepare-std.sh`, which copies nightly `rust-src` and applies `patches/libc-arm-nto.patch` and `patches/std-bb10.patch`.
2. Builds `sample/` with `cargo +nightly -Zbuild-std=std,panic_abort` and target `armv7-unknown-nto-bb10`.
3. Links through `bb10-cc`.
4. Writes `dist/hello-std`.

`file dist/hello-std` should report an ELF 32-bit ARM executable with interpreter `/usr/lib/ldqnx.so.2`.

Cargo config at `.cargo/config.toml` already selects `targets/armv7-unknown-nto-bb10.json`, `scripts/bb10-linker.sh`, and `build-std`. Custom target JSON also needs `-Zjson-target-spec` (set in that config) and rustc `-Zunstable-options`.

## Run the sample on a Q10

USB-connect the Q10, turn Development Mode on, then:

```bash
bash scripts/run-q10.sh
```

Success is stdout `rust-std-bb10: ok` and exit 0. The script copies `dist/hello-std` to `/tmp/hello-std` over SSH: host `Q10_HOST` default `169.254.0.1`, user `devuser`, key `Q10_KEY` default `~/.ssh/bb10_q10`.

Manual copy and run, with the Q10 legacy SSH flags:

```bash
ssh -i ~/.ssh/bb10_q10 -oIdentitiesOnly=yes -oBatchMode=yes -oConnectTimeout=8 \
  -oStrictHostKeyChecking=no \
  -oHostKeyAlgorithms=ssh-rsa -oPubkeyAcceptedAlgorithms=+ssh-rsa \
  -oKexAlgorithms=diffie-hellman-group14-sha1 \
  -oCiphers=aes128-ctr -oMACs=hmac-sha1 \
  devuser@169.254.0.1 'cat > /tmp/hello-std && chmod 755 /tmp/hello-std' < dist/hello-std

ssh -i ~/.ssh/bb10_q10 -oIdentitiesOnly=yes -oBatchMode=yes -oConnectTimeout=8 \
  -oStrictHostKeyChecking=no \
  -oHostKeyAlgorithms=ssh-rsa -oPubkeyAcceptedAlgorithms=+ssh-rsa \
  -oKexAlgorithms=diffie-hellman-group14-sha1 \
  -oCiphers=aes128-ctr -oMACs=hmac-sha1 \
  devuser@169.254.0.1 '/tmp/hello-std'
```

## Run the std runtime tests on a Q10

`checks/std-tests` is a test binary for threads, sync primitives, TCP, UDP, Unix sockets, DNS and processes. With the Q10 connected:

```bash
bash scripts/run-std-tests.sh            # all tests
bash scripts/run-std-tests.sh tcp_       # tests whose name contains tcp_
bash scripts/run-std-tests.sh --inline   # all tests in one process
```

Each test runs in its own child process, because a panic aborts the process (`panic = abort`). The device prints one `PASS` / `FAIL` / `SKIP` line per test and a summary. The script exits with the device exit code, 0 when no test failed. The binary is also copied to `dist/std-tests`.

## Crates that use libc: getrandom and rand

`getrandom` 0.2, 0.3 and 0.4, and `rand` 0.9 on top of them, work on BB10 without patches. On `target_os = "nto"` they read `/dev/urandom` through `libc::open` / `read`. They only need the patched `libc`:

- `.cargo/config.toml` patches `libc` from crates.io to `.work/rust-src/library/vendor/libc-0.2.191`. A crate built from this module root picks that up. A crate elsewhere needs the same `[patch.crates-io]` entry.
- Cargo ignores the patch when a dependency asks for a newer `libc` than 0.2.191. The unpatched crates.io `libc` then fails with `Unsupported arch`. Pin such dependencies, or move the module to a newer nightly whose vendored `libc` is newer.

`/dev/urandom` on the Q10 delivers about 1 MiB/s. Use it for seeds and keys. For bulk random data use a seeded generator such as `rand::rng()`.

Run the tests with the Q10 connected:

```bash
bash scripts/run-getrandom-tests.sh
```

## mio

`mio` 1.x works on BB10 with a small patch, `patches/crates/mio-1.2.6.patch`. On `target_os = "nto"` mio already uses its `poll(2)` selector and a pipe waker. The patch only handles close-on-exec. BB10 has no `SOCK_CLOEXEC`, so for `nto66bb` `socket()` and `socketpair()` set `FD_CLOEXEC` with `fcntl` instead.

`scripts/prepare-std.sh` runs `scripts/prepare-crates.sh`. That script copies every crate named in `patches/crates/<name>-<version>.patch` from the Cargo registry (fetching it if missing) to `.work/crates/`, then applies the patch. `.cargo/config.toml` patches `mio`, `socket2` and `ring` to those copies. Cargo uses a patch only when the lock file resolves the crate to exactly the patched version. After a version bump, add a patch for the new version and update `.cargo/config.toml`.

Every `[patch.crates-io]` path must exist, or Cargo refuses to build anything from this module root. Run `scripts/prepare-std.sh` after a fresh checkout.

```bash
bash scripts/run-mio-tests.sh
```

## tokio

`tokio` 1.x with `features = ["full"]` runs on BB10 on top of the patched `mio` and a patched `socket2` (`patches/crates/socket2-0.6.7.patch`). tokio itself needs no patch. The `socket2` patch:

- uses `TCP_KEEPALIVE` for the keepalive idle time, as on QNX 7.0 / 7.1 (io-pkt has no `TCP_KEEPIDLE`);
- does not OR `SOCK_CLOEXEC` into the socket type (`FD_CLOEXEC` is already set with `fcntl`);
- makes `try_clone` use `F_DUPFD` and then `FD_CLOEXEC`.

```bash
bash scripts/run-tokio-tests.sh
```

BB10 `/tmp` (and so `std::env::temp_dir()`) is a symlink to `/dev/shmem`. There `mkdir` and `rmdir` fail, a directory exists only while a file path contains it, and atime always equals mtime. Put directories and timestamp-sensitive files under `$HOME` or the app data directory.

## ring and rustls (TLS)

`ring` 0.17 builds for BB10 with `patches/crates/ring-0.17.14.patch`. `rustls` 0.23 (ring provider) and `tokio-rustls` 0.26 need no patch. The ring patch:

- builds ring's ARM assembly for `nto` (perlasm `linux32`: ELF, ARM EABI). On arm, ring's Rust and C code always call the assembly, so without it the link fails (`bn_mul_mont_nohw` undefined);
- lets `SystemRandom` use `getrandom` 0.2, which reads `/dev/urandom` on BB10;
- detects NEON at runtime from the QNX system page (`cpuinfo` flags, `ARM_CPU_FLAG_NEON` on every CPU), so ring uses its NEON AES, GHASH, ChaCha20 and SHA code on the Q10 (Krait). Set `RING_BB10_NEON=0` in the environment to force the portable code.

ring's C and assembly compile through cc-rs. `.cargo/config.toml` points cc-rs at `scripts/bb10-cc.sh` and `scripts/bb10-ar.sh` (`bb10-cc` / `llvm-ar`, in Docker when not on the host, via `scripts/bb10-tool.sh`). It also sets `CRATE_CC_NO_DEFAULTS=1`, because cc-rs adds qcc `-V` flags for every nto target and fails for arm. That variable is not per target, so it also removes cc-rs default flags from host C builds in this module.

```bash
bash scripts/run-tls-tests.sh
```

Use the ring provider explicitly (`rustls::crypto::ring::default_provider()`); rustls marks it deprecated only because it has no post-quantum key exchange. `aws-lc-rs` is not ported.

Performance on the Q10, with NEON detected (and with `RING_BB10_NEON=0`): AES-128-GCM about 28 MiB/s (7), ChaCha20-Poly1305 about 50 MiB/s (29), SHA-256 about 100 MiB/s (55), TLS 1.3 bulk data about 14 MiB/s (2.5). A TLS 1.3 handshake with X25519 takes about 27 ms. ChaCha20-Poly1305 is still the fastest suite here; to prefer it, put `TLS13_CHACHA20_POLY1305_SHA256` first in the provider's `cipher_suites`.

## Apply the helper to Zalo10Headless

Headless starts the Rust `std` helper as a second process. The helper is packaged at `native/rust/hello-std` and appears on the device under `app/native/rust/hello-std`.

```mermaid
flowchart TD
  module[rust-std-bb10] --> build[scripts/build-sample.sh]
  build --> helper[dist/hello-std]
  helper --> bar[BAR native/rust/hello-std]
  cmake[zalo10-build CMake] --> headless[Zalo10Headless]
  headless --> bar
  bar --> q10[Q10 app/native]
  q10 --> spawn[Zalo10Headless QProcess]
  spawn --> run[app/native/rust/hello-std]
```

### 1. Prove the helper on the Q10

Build and run the sample with the two sections above. Continue only after the Q10 prints `rust-std-bb10: ok`.

### 2. Point the helper crate at Headless work

Keep using `sample/` for the first Headless smoke test. For real Headless work, copy `sample/` to a new crate in this module, keep `crate-type` as a binary, and rebuild with the same target and linker:

```bash
bash scripts/prepare-std.sh
cargo +nightly build -Zbuild-std=std,panic_abort \
  --target targets/armv7-unknown-nto-bb10.json \
  --manifest-path sample/Cargo.toml
cp sample/target/armv7-unknown-nto-bb10/debug/hello-std dist/hello-std
chmod +x dist/hello-std
```

Replace `sample/Cargo.toml` with the new crate manifest when that crate exists. The binary name in `dist/` can stay `hello-std` for the first Headless smoke test.

Panic strategy is abort. A panic in the helper ends that helper process. Headless keeps running.

### 3. Put the helper in the BAR

`Zalo10/bar-descriptor.xml` needs a native asset next to the existing `phonesync/sync2` entry:

```xml
<asset path="rust/hello-std" type="Qnx/Elf">rust/hello-std</asset>
```

Place the file where the packager can read it, for example `Zalo10/rust/hello-std`:

```bash
mkdir -p ~/Documents/BB10/Zalo10/rust
cp dist/hello-std ~/Documents/BB10/Zalo10/rust/hello-std
chmod 755 ~/Documents/BB10/Zalo10/rust/hello-std
```

`zalo10-build/package-bar.py` currently replaces files that already exist in the overlay BAR: `native/Zalo10.so`, `native/Zalo10Headless`, and optional `native/phonesync/sync2`. A new `native/rust/hello-std` entry has to be present in the source BAR first, or `package-bar.py` has to learn how to add that path. After the helper is in a BAR once, later overlays can replace it the same way as `sync2`.

The BAR already declares `run_native`, which Headless needs to start the helper.

### 4. Start the helper from Zalo10Headless

Resolve the helper the same way Phone Sync resolves `phonesync/sync2`, then start it with `QProcess`. Add this in Headless, for example from `ServiceController` after the service is ready:

```cpp
static QString rustStdHelperPath()
{
    const QString path = QString::fromLatin1("rust/hello-std");
    const QStringList candidates = QStringList()
        << QDir::current().absoluteFilePath(path)
        << QDir::current().absoluteFilePath(QString::fromLatin1("app/native/") + path)
        << QDir(QCoreApplication::applicationDirPath()).absoluteFilePath(path);
    foreach (const QString &candidate, candidates)
        if (QFileInfo(candidate).isExecutable()) return candidate;
    return QString();
}

const QString helper = rustStdHelperPath();
if (helper.isEmpty()) {
    qWarning() << "rust-std-bb10 helper missing";
} else {
    QProcess *process = new QProcess(this);
    process->setProcessChannelMode(QProcess::MergedChannels);
    process->start(helper, QStringList());
}
```

Includes needed: `<QProcess>`, `<QDir>`, `<QFileInfo>`, `<QCoreApplication>`, `<QStringList>`.

Read `process->readAllStandardOutput()` when the process finishes. The smoke helper writes `rust-std-bb10: ok`.

`Zalo10Headless` already links `QtCore`, so `QProcess` is available. Rebuild Headless through `zalo10-build`, not through the stale `Zalo10Headless.pro`.

### 5. Rebuild and install the BAR

From the BB10 workspace, using the existing overlay flow in `zalo10-build/README.md`:

```bash
BB10_BUILD_ID=69 BB10_M3_TRACE=1 \
  ./zalo10-build/build-bar.sh --overlay ./Zalo10-1.6.0.68-BB10-M5.2-v2.bar
```

Bump `BB10_BUILD_ID` on every package. Sideload the new development BAR, start the Headless service, and confirm the helper ran: Headless log line, helper stdout, or both.

On the Q10 the packaged helper path is:

```text
/accounts/1000/appdata/com.BerryLife.Zalo10.testDev_Life_Zalo108ff545d2/app/native/rust/hello-std
```

SSH in and run that path once to confirm the packaged bits match `dist/hello-std`.

## Contributing: GitHub flow

`main` changes only through pull requests. Branch protection on GitHub refuses direct pushes, force pushes and deleting `main`, for admins too. A pull request needs no approval but must have every review conversation resolved.

```bash
git config core.hooksPath .githooks   # once per clone: pre-push refuses main locally
git switch -c <topic>
git push -u origin <topic>
gh pr create --base main
```

## Layout

| Path | Role |
| --- | --- |
| `targets/armv7-unknown-nto-bb10.json` | Custom rustc target for Q10 |
| `libc/arm.rs` | ARM nto types and ABI pieces |
| `patches/libc-arm-nto.patch` | Wire ARM `libc` into vendored `libc` |
| `patches/std-bb10.patch` | Minimum `std` sys changes for start, print, exit |
| `scripts/prepare-std.sh` | Copy nightly `rust-src` and apply both patches |
| `scripts/bb10-linker.sh` | Link through `bb10-cc` |
| `scripts/build-sample.sh` | Build `dist/hello-std` |
| `scripts/run-q10.sh` | Copy the sample to a Q10 and run it |
| `checks/libc-layout.c` | Header layout and constant asserts, compiled by `bb10-cc` |
| `checks/std-tests/` | Runtime tests: threads, sync, TCP, UDP, Unix sockets, DNS, processes |
| `scripts/run-std-tests.sh` | Build `checks/std-tests`, run it on a Q10 |
| `checks/getrandom-tests/` | Runtime tests for `getrandom` 0.2 / 0.3 / 0.4 and `rand` 0.9 |
| `scripts/run-getrandom-tests.sh` | Build `checks/getrandom-tests`, run it on a Q10 |
| `patches/crates/` | Patches for crates.io crates, one `<name>-<version>.patch` each (now `mio-1.2.6`, `socket2-0.6.7`, `ring-0.17.14`) |
| `scripts/prepare-crates.sh` | Copy those crates from the Cargo registry to `.work/crates/` and patch them |
| `checks/tokio-tests/` | Runtime tests for `tokio` 1.x (full) and the patched `socket2` paths |
| `scripts/run-tokio-tests.sh` | Build `checks/tokio-tests`, run it on a Q10 |
| `checks/tls-tests/` | Runtime tests for `ring` (RFC / NIST vectors), `rustls` and `tokio-rustls` |
| `checks/tls-tests/certs/` | Test PKI (`gen.sh` regenerates it; test-only keys) |
| `scripts/run-tls-tests.sh` | Build `checks/tls-tests`, run it on a Q10 |
| `.githooks/pre-push` | Refuses pushes to `main` (enable with `git config core.hooksPath .githooks`) |
| `scripts/bb10-tool.sh` | Run a BB10 toolchain command on the host or in Docker |
| `scripts/bb10-cc.sh`, `scripts/bb10-ar.sh` | C compiler and archiver for cc-rs build scripts (ring) |
| `checks/mio-tests/` | Runtime tests for `mio` 1.x: poll, waker, TCP, UDP, Unix sockets, pipes |
| `scripts/run-mio-tests.sh` | Build `checks/mio-tests`, run it on a Q10 |
| `scripts/run-check-q10.sh` | Shared helper: build `checks/<name>`, copy to the Q10, run |
| `scripts/check-libc-crosscheck.sh` | Compare header values with the patched Rust `libc` (exit 1 on difference) |
| `sample/` | Sample crate |
| `dist/hello-std` | ARM BB10 executable used as the first Headless helper |
| `DESIGN.md` | Module contract |
