# rust-std-bb10

This repository ports Rust `std` to BlackBerry 10.3.3 (QNX Neutrino 6.6, ARMv7 soft-float) so a normal Rust program can be built on a Linux host and run on a BlackBerry Q10.

Official Rust has QNX targets only for QNX 7/8 on AArch64 and x86_64. BB10 has no official target. This tree supplies the missing pieces: a custom rustc target, ARM `libc` for QNX 6.6, `std` patches, and BB10 fixes for a few crates.io crates. The C linker is `bb10-cc` from the BB10 NDK 10.3.1 toolchain.

A developer uses this repo to compile a Rust `std` binary for BB10, copy it to a Q10, and run it. The sample program prints:

```text
rust-std-bb10: ok
```

The port does not rebuild rustc or LLVM. Nightly `cargo -Zbuild-std` compiles `std` from patched `rust-src`. Design details are in `DESIGN.md`. Longer porting notes are in `rust-qnx66-bb10-porting-notes.md`.

## What you can build

| Layer | Status on BB10.3.3 / Q10 |
| --- | --- |
| Rust `std` | Threads, sync, filesystem, TCP, UDP, Unix sockets, DNS, processes |
| `getrandom` 0.2 / 0.3 / 0.4, `rand` 0.9 | Works with the patched `libc`; reads `/dev/urandom` |
| `mio` 1.2.6 | Works with `patches/crates/mio-1.2.6.patch` |
| `tokio` 1.x (`full`) | Works on patched `mio` and `socket2` 0.6.7 |
| `ring` 0.17.14, `rustls` 0.23, `tokio-rustls` 0.26 | `ring` needs a patch; rustls uses the ring provider |

Runtime suites in `checks/` were run on a Q10: `std` 43, `getrandom` 15, `mio` 16, `tokio` 21, TLS 16.

## How a build works

The custom target, patched `libc`/`std`, and optional crate patches join in one nightly `build-std` compile. `bb10-cc` links the ARM binary.

```mermaid
flowchart TD
  target[targets/armv7-unknown-nto-bb10.json] --> prepare[scripts/prepare-std.sh]
  libc[libc/arm.rs plus patches/libc-arm-nto.patch] --> prepare
  stdp[patches/std-bb10.patch] --> prepare
  crates[patches/crates] --> prepare
  prepare --> cargo["cargo +nightly -Zbuild-std=std,panic_abort"]
  cargo --> linker[scripts/bb10-linker.sh]
  linker --> bb10cc[bb10-cc]
  bb10cc --> bin[ARM BB10 executable]
  bin --> q10[BB10.3.3 Q10]
```

`scripts/prepare-std.sh` copies the nightly `rust-src` into `.work/`, applies the patches, and points Cargo at that tree. Run Cargo from this repository root so `.cargo/config.toml` is used.

## Requirements

| Piece | Value |
| --- | --- |
| Device | BlackBerry Q10, BB10 10.3.3, QNX, ARM EABI5, soft-float |
| Rust | nightly with `rust-src` (checked with `rustc 1.103.0-nightly (f80689d74 2026-12-18)`) |
| C driver | `bb10-cc` (NDK 10.3.1) |
| Docker image | `ghcr.io/xiazy/blackberry10-toolchain` when host `bb10-cc` is missing |
| Target | `armv7-unknown-nto-bb10`, `env = "nto66bb"` |

```bash
rustup toolchain install nightly
rustup component add rust-src --toolchain nightly
docker pull ghcr.io/xiazy/blackberry10-toolchain
```

Pin that nightly for a given build. Custom target JSON is unstable across rustc versions.

After a fresh checkout, run `bash scripts/prepare-std.sh` once. `.cargo/config.toml` patches `libc`, `mio`, `socket2`, and `ring` to paths under `.work/`. Those paths must exist before Cargo will build.

## Quick start

```bash
bash scripts/build-sample.sh
bash scripts/run-q10.sh
```

`build-sample.sh` writes `dist/hello-std`. `run-q10.sh` copies it to `/tmp/hello-std` on the Q10 and runs it. Success is stdout `rust-std-bb10: ok` and exit 0.

USB-connect the Q10 and turn Development Mode on first. SSH defaults: host `169.254.0.1`, user `devuser`, key `~/.ssh/bb10_q10`. Override with `Q10_HOST`, `Q10_USER`, and `Q10_KEY`.

`file dist/hello-std` should report an ELF 32-bit ARM executable with interpreter `/usr/lib/ldqnx.so.2`.

## Build your own crate

From this repository root:

```bash
bash scripts/prepare-std.sh
cargo +nightly build -Zbuild-std=std,panic_abort \
  --target targets/armv7-unknown-nto-bb10.json \
  --manifest-path /path/to/your-crate/Cargo.toml
```

Keep the crate lock file on `libc` 0.2.191. A dependency that asks for a newer `libc` makes Cargo skip the BB10 patch, and crates.io `libc` then fails with `Unsupported arch`.

Panic strategy is abort. A panic ends that process.

## Runtime tests on a Q10

Connect the Q10, then run one suite at a time:

```bash
bash scripts/run-std-tests.sh
bash scripts/run-getrandom-tests.sh
bash scripts/run-mio-tests.sh
bash scripts/run-tokio-tests.sh
bash scripts/run-tls-tests.sh
```

Each suite builds `checks/<name>`, copies the binary to the Q10, and returns the device exit code. `run-std-tests.sh` can take a name filter or `--inline`. Tests print `PASS` / `FAIL` / `SKIP` and a summary.

## Platform notes

- BB10 has no ELF TLS. `thread_local!` uses `pthread_key_*`.
- BB10 `libc` has no `*at` calls, no `SOCK_CLOEXEC`, and no `F_DUPFD_CLOEXEC`. The patches use path-based calls and `fcntl(FD_CLOEXEC)`.
- `/tmp` is a symlink to `/dev/shmem`. `mkdir` and `rmdir` fail there, and atime equals mtime. Put directories and timestamp-sensitive files under `$HOME` or the app data directory.
- `/dev/urandom` on the Q10 is about 1 MiB/s. Use it for seeds and keys. For bulk random data use a seeded generator such as `rand::rng()`.
- Use the ring provider explicitly: `rustls::crypto::ring::default_provider()`. Set `RING_BB10_NEON=0` to force portable crypto code.
- `aws-lc-rs` and `zstd-sys` are not ported.

On the Q10 with NEON detected: AES-128-GCM about 28 MiB/s, ChaCha20-Poly1305 about 50 MiB/s, SHA-256 about 100 MiB/s, TLS 1.3 bulk about 14 MiB/s, TLS 1.3 X25519 handshake about 27 ms.

## Optional: start a helper from Zalo10Headless

This repository does not contain Zalo10 sources. A C++ app such as `Zalo10Headless` can package a binary built here and start it with `QProcess`, the same way Phone Sync starts `phonesync/sync2`. Package the helper as `native/rust/hello-std`. On the device that path is `app/native/rust/hello-std`.

## Contributing

`main` changes only through pull requests.

```bash
git config core.hooksPath .githooks   # once per clone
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
| `patches/std-bb10.patch` | `std` sys changes for BB10 |
| `patches/crates/` | crates.io patches: `mio` 1.2.6, `socket2` 0.6.7, `ring` 0.17.14 |
| `scripts/prepare-std.sh` | Patch `rust-src` and crates |
| `scripts/bb10-linker.sh` | Link through `bb10-cc` |
| `scripts/build-sample.sh` | Build `dist/hello-std` |
| `scripts/run-q10.sh` | Run the sample on a Q10 |
| `scripts/run-*-tests.sh` | Build and run a `checks/` suite on a Q10 |
| `checks/` | Layout asserts, libc cross-check, runtime tests |
| `sample/` | Hello-world crate |
| `DESIGN.md` | Module contract |
| `LICENSE` | MIT |

## License

MIT. See `LICENSE`.
