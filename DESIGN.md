# rust-std-bb10 design

Standalone BB10.3.3 module. Other developers use this folder alone: custom target, ARM `libc` for QNX nto, the minimum `std` surface, a sample binary, and a Q10 run check. Zalo10 sources are not part of the module.

Nightly `rustc` that this design was checked against: `libc` crate `0.2.191` vendored under `library/vendor/libc-0.2.191`. Later coder steps follow that tree unless a newer nightly moves the same files.

## Module layout

| Path | Role |
| --- | --- |
| `DESIGN.md` | This contract |
| `targets/armv7-unknown-nto-bb10.json` | Custom rustc target for Q10 |
| `libc/arm.rs` | ARM nto types, `mcontext`, `jmp_buf` |
| `patches/libc-arm-nto.patch` | Wire `libc/arm.rs` into vendored `libc` and apply BB10 ABI overrides |
| `checks/libc-layout.c` | `sizeof` / `offsetof` probe compiled by `bb10-cc` |
| `checks/crosscheck/` | Item list and helpers that compare header values with the patched Rust `libc` |
| `checks/std-tests/` | Runtime tests run on the Q10, one child process per test |
| `scripts/run-std-tests.sh` | Build `checks/std-tests`, copy to the Q10, run, return the device exit code |
| `checks/getrandom-tests/` | Runtime tests for `getrandom` 0.2 / 0.3 / 0.4 and `rand` 0.9 |
| `scripts/run-getrandom-tests.sh` | Build `checks/getrandom-tests`, run it on the Q10 |
| `patches/crates/mio-1.2.6.patch` | BB10 close-on-exec fix for `mio` |
| `scripts/prepare-crates.sh` | Copy crates named in `patches/crates/` from the registry to `.work/crates/` and patch them; called by `prepare-std.sh` |
| `patches/crates/socket2-0.6.7.patch` | BB10 fixes for `socket2` (used by tokio) |
| `checks/tokio-tests/` | Runtime tests for `tokio` 1.x (full) |
| `scripts/run-tokio-tests.sh` | Build `checks/tokio-tests`, run it on the Q10 |
| `patches/crates/ring-0.17.14.patch` | BB10 fixes for `ring` (ARM asm, `SystemRandom`) |
| `checks/tls-tests/` | Runtime tests for `ring`, `rustls`, `tokio-rustls`; test PKI in `certs/` |
| `scripts/run-tls-tests.sh` | Build `checks/tls-tests`, run it on the Q10 |
| `scripts/bb10-tool.sh`, `bb10-cc.sh`, `bb10-ar.sh` | cc-rs compiler and archiver (`bb10-cc`, `llvm-ar`; Docker fallback) |
| `checks/mio-tests/` | Runtime tests for `mio` 1.x |
| `scripts/run-mio-tests.sh` | Build `checks/mio-tests`, run it on the Q10 |
| `scripts/run-check-q10.sh` | Shared build, copy and run helper used by the two scripts above |
| `scripts/check-libc-crosscheck.sh` | Run that comparison; exit 1 on any difference |
| `patches/std-bb10.patch` | Minimum `std` sys changes for start, print, exit |
| `scripts/prepare-std.sh` | Copy nightly `rust-src`, apply both patches |
| `scripts/bb10-linker.sh` | Link through `bb10-cc` |
| `.cargo/config.toml` | Target linker, `build-std` |
| `checks/hello-std/` | Compile probe used before the user-facing sample |
| `sample/Cargo.toml` | Sample crate |
| `sample/src/main.rs` | Prints `rust-std-bb10: ok` and exits |
| `scripts/build-sample.sh` | Docker build of `dist/hello-std` |
| `dist/hello-std` | ARM BB10 executable |
| `scripts/run-q10.sh` | Copy to Q10, run, print device stdout |
| `README.md` | Rebuild instructions for another developer |

The module root is this folder. Builds must not read Zalo10, Cascades, or QML trees.

## Build and run path

Target, ARM `libc`, and the minimum `std` patches join in one nightly `build-std` compile. The linker is `bb10-cc` from `ghcr.io/xiazy/blackberry10-toolchain`. The sample binary then runs on the Q10.

```mermaid
flowchart TD
  target[targets/armv7-unknown-nto-bb10.json] --> prepare[scripts/prepare-std.sh]
  libc[libc/arm.rs plus patches/libc-arm-nto.patch] --> prepare
  stdp[patches/std-bb10.patch] --> prepare
  prepare --> cargo["cargo +nightly -Zbuild-std=std,panic_abort"]
  cargo --> linker[scripts/bb10-linker.sh]
  linker --> bb10cc[bb10-cc in ghcr.io/xiazy/blackberry10-toolchain]
  bb10cc --> dist[dist/hello-std]
  dist --> run[scripts/run-q10.sh]
  run --> q10[BB10.3.3 Q10]
```

## Custom target

File: `targets/armv7-unknown-nto-bb10.json`.

CPU and ABI match `bb10-cc` ARM defaults: `--target=armv7-none-eabi -marm -mcpu=cortex-a9 -mfpu=vfpv3-d16 -mfloat-abi=softfp -mno-unaligned-access`. rustc `llvm-floatabi` accepts only `soft` or `hard`. Use `soft` so the calling convention stays the BB10 EABI soft-float convention (`softfp` in the C driver: VFP instructions, integer registers for float args). Do not set `hard`.

| Field | Value |
| --- | --- |
| `arch` | `arm` |
| `os` | `nto` |
| `env` | `nto66bb` |
| `vendor` | `unknown` |
| `abi` | `eabi` |
| `llvm-target` | `armv7-none-eabi` |
| `llvm-floatabi` | `soft` |
| `target-pointer-width` | `32` |
| `target-endian` | `little` |
| `target-c-int-width` | `32` |
| `data-layout` | `e-m:e-p:32:32-Fi8-i64:64-v128:64:128-a:0:32-n32-S64` |
| `cpu` | `cortex-a9` |
| `features` | `+v7,+vfp3d16,-neon,+strict-align` |
| `max-atomic-width` | `64` |
| `has-thread-local` | `false` |
| `panic-strategy` | `abort` |
| `dynamic-linking` | `true` |
| `position-independent-executables` | `true` |
| `static-position-independent-executables` | `true` |
| `relocation-model` | `pic` |
| `target-family` | `["unix"]` |
| `executables` | `true` |
| `linker-flavor` | `gnu-cc` |
| `linker` | path or name resolved to `scripts/bb10-linker.sh` |
| `metadata.description` | must contain the substring `softfp` |

`has-thread-local` stays false because BB10 has no ELF TLS (`__tls_get_addr`, `__aeabi_read_tp`, and `__emutls_get_address` are absent). `thread_local!` then uses `pthread_key_*`, which `std` already does for `target_os = "nto"`.

`env = "nto66bb"` keeps `cfg(target_os = "nto")` and leaves QNX 7 `nto70` / `nto71` cfgs inactive. `std` code that is nto70-only must be extended for BB10 in `patches/std-bb10.patch`.

Load check: `rustc +nightly -Zunstable-options --print cfg --target targets/armv7-unknown-nto-bb10.json` prints `target_os="nto"`. Custom target JSON is unstable; rustc requires `-Zunstable-options`, and Cargo requires `-Zjson-target-spec`.

## ARM libc

Vendored `libc` 0.2.191 supports nto on `x86_64` and `aarch64` only. `src/unix/nto/arch/mod.rs` panics on every other arch. This module adds ARM.

Canonical source: `libc/arm.rs`.

`patches/libc-arm-nto.patch` must:

1. Install that file as `library/vendor/libc-0.2.191/src/unix/nto/arch/arm.rs`.
2. Teach `arch/mod.rs` to select `target_arch = "arm"`.
3. Override nto defaults that follow QNX 7 64-bit layouts and do not match NDK 10.3.1 headers compiled by `bb10-cc` with default flags.

BB10 ARM ABI measured from those headers and `bb10-cc`:

| Item | BB10.3.3 value |
| --- | --- |
| `c_char` | unsigned (`CHAR_MIN` is 0) |
| `c_long` | 32-bit |
| `wchar_t` | unsigned 32-bit |
| `time_t` | 32-bit (`_Uint32t`) |
| `off_t` | 32-bit (`__OFF_BITS__` default 32) |
| `ino_t` | 32-bit in the default `struct stat` / `struct dirent` |
| `pthread_t` | 32-bit int |
| `struct timespec` | 8 bytes |
| `struct stat` | 72 bytes; `st_mtime` / `st_atime` / `st_ctime` are `time_t`, no `st_mtim` |
| `mcontext_t` | `ARM_CPU_REGISTERS` (`gpr[16]` + `spsr`) plus `ARM_FPU_REGISTERS` |
| `jmp_buf` | `__JMPBUFSIZE` 64, align `double` |
| errno | `__get_errno_ptr` |

`libc/arm.rs` holds `wchar_t`, `time_t`, `mcontext_t` and its register structs, `stack_t` and `jmp_buf`. `c_char`, `pthread_t` and `pthread_key_t` already match through rustc and `nto/mod.rs`.

Overrides in the same patch, gated on ARM nto / `nto66bb`:

- `off_t`, `ino_t`, `struct stat`, `struct dirent` match the 32-bit default headers.
- `SOCK_CLOEXEC` is not in BB10 `sys/socket.h`. Do not emit QNX 7 `0x10000000` for this target.
- `pthread_attr_t` is 76 bytes (`struct _thread_attr`), not the QNX 7 100-byte layout.
- `O_ACCMODE` is 3. Record locks use the 32-bit commands `F_SETLK` 6, `F_SETLKW` 7, `F_GETLK` 14, `F_ALLOCSP` 10, `F_FREESP` 11 to pair with the 32-bit `flock`; 106/107/110/111/114 are the `*64` commands.
- `F_DUPFD_CLOEXEC` and `AT_FDCWD` are not in BB10 headers. Do not emit them.
- Do not declare symbols that `libc.so.3` does not export: `getrandom`, `getentropy`, `arc4random_buf`, `openat`, `fstatat`, `pipe2`, `dup3`, `accept4`, `sigaltstack`, `pthread_getattr_np`, `memmem`, `linkat`, `unlinkat`, `mkdirat`, `renameat`, `fchmodat`, `fchownat`, `symlinkat`, `readlinkat`, `faccessat`, `mkfifoat`, `mknodat`, `utimensat`. `libc.so.3` exports no `*at` function. `futimens` is also absent and is not declared for `nto66bb`. `iofdinfo` (`sys/iomgr.h`) is declared.
- `socket`, `accept`, `bind`, `connect`, `socketpair`, `getaddrinfo` live in `libsocket.so.3`.
- Present and usable: `posix_spawn`, `posix_memalign`, `clock_gettime`, `mmap`, `mprotect`, `pthread_key_create`, `pthread_setname_np`, `dl_iterate_phdr`, `pipe`, `stat64`, `open64`, `isatty`, `write`.

`checks/libc-layout.c` includes the NDK headers and asserts the sizes and offsets above, plus pthread, signal, socket, `addrinfo` layouts and about 90 `O_*` / `F_*` / `SO_*` / errno / `PTHREAD_*` constants. Step 03 compiles it with `bb10-cc` inside `ghcr.io/xiazy/blackberry10-toolchain`.

`scripts/check-libc-crosscheck.sh` measures the same 134 items from both sides: the headers through `bb10-cc -S`, and the patched Rust `libc` through `rustc --emit asm` for this target. It prints every difference and exits 1; it currently reports 0 differences. Constants the patched Rust `libc` does not define are found from rustc `cannot find value` errors and compared as missing; any other build error stops the check. Run `scripts/prepare-std.sh` first. Full `libc-test` stays out of scope.

Do not vendor the whole `rust-lang/libc` crate. Keep `libc/arm.rs` plus the patch.

## Minimum std patch surface

Nightly `std` already treats `target_os = "nto"` as Unix: PAL `sys/pal/unix`, errno via `__get_errno_ptr`, random bytes from `/dev/urandom` (`sys/random/unix_legacy.rs`), `pipe` without `pipe2`, `accept` without `accept4`, path-based `remove_dir_all`, stack-overflow handler `handler_none` (no `sigaltstack`). Keep those paths.

`patches/std-bb10.patch` changes only what BB10 still breaks for a binary that starts, prints, and exits:

| Area | Required change |
| --- | --- |
| `struct stat` times | `sys/fs/unix.rs` reads `st_mtim` on nto. BB10 `stat` has `st_mtime`. Map times from `st_mtime` / `st_atime` / `st_ctime`. |
| `link` | `sys/fs/unix.rs` uses `linkat` unless `target_env = "nto70"`. BB10 has `link`, not `linkat`. Use `link` for `nto66bb`. |
| `SOCK_CLOEXEC` | nto socket creation ORs `SOCK_CLOEXEC`. BB10 headers lack that flag. Create the socket, then `fcntl(FD_CLOEXEC)`. |
| backtrace | Keep panic abort. Do not require QNX 7 `__my_thread_exit` handling. |
| `try_clone` | `os/fd/owned.rs` uses `F_DUPFD_CLOEXEC`. BB10 lacks it: use `F_DUPFD`, then `fcntl(F_SETFD, FD_CLOEXEC)`. |
| `set_permissions_nofollow` | Skip the `fchmodat` path for `nto66bb`; the existing `open(O_NOFOLLOW)` + `fchmod` fallback runs. |
| `File::set_times` | No `futimens`: `fstat`, resolve the path with `iofdinfo`, then `utimes`. An omitted time keeps its `fstat` value. |
| path `set_times` | No `utimensat`: `stat`, then `utimes`. `set_times_nofollow` returns `Unsupported` (no `lutimes`). |
| `libc` | `std` keeps using the patched vendored `libc`. |

Out of this patch: `getrandom`, `mio`, tokio, `ring`, rustls, `zstd-sys`, full `std` tests.

`scripts/prepare-std.sh` copies nightly `rust-src` to a writable tree under `.work/rust-src`, applies `patches/libc-arm-nto.patch` and `patches/std-bb10.patch`, and makes `cargo +nightly build -Zbuild-std=std,panic_abort` compile that tree.

`.cargo/config.toml` selects `targets/armv7-unknown-nto-bb10.json` and `scripts/bb10-linker.sh`. `scripts/bb10-linker.sh` invokes `bb10-cc` with the NDK 10.3.1 sysroot. `bb10-cc` already adds `crt1.o`, `-lc`, and the dynamic linker `/usr/lib/ldqnx.so.2`. The wrapper also passes `-lsocket` so `std` net objects can link. If host `bb10-cc` is missing, the wrapper runs `bb10-cc` through `docker run --platform linux/amd64 ghcr.io/xiazy/blackberry10-toolchain`.

Compile probe for step 04: `checks/hello-std`. User-facing sample comes later.

## getrandom

Added after the first version, at the user's request. `getrandom` 0.2.17, 0.3.4 and 0.4.4 select their `use_file` backend for `target_os = "nto"`: open `/dev/urandom` once with `O_CLOEXEC`, keep the fd, `read` from it, errno through `__get_errno_ptr`. All of these exist in BB10 `libc.so.3`, and the patched `libc` declares them. No getrandom patch is needed.

Requirements:

- The crate graph must resolve `libc` to the patched vendored copy (`[patch.crates-io]` in `.cargo/config.toml`). Cargo uses the patch only while every dependency accepts `libc` 0.2.191.
- `checks/getrandom-tests` covers sizes from 0 to 1 MiB, `fill_uninit`, `u32` / `u64`, 16 threads making the first call of a process together, fd reuse and `FD_CLOEXEC`, a loose byte distribution check, throughput, and `rand` 0.9 (`rand::rng`, `StdRng::from_os_rng`, `OsRng`).

Measured on the Q10: `/dev/urandom` delivers about 1.1 MiB/s.

## mio

Added after the first version, at the user's request. `mio` 1.2.6 already treats `target_os = "nto"` as a `poll(2)` platform: `selector/poll.rs`, `waker/pipe.rs`, `pipe()` plus `fcntl` instead of `pipe2`, `accept` plus `fcntl` instead of `accept4`. `POLLRDHUP` is Linux-only there.

The only break is close-on-exec. For nto mio ORs `SOCK_CLOEXEC` into `socket()` and skips `FD_CLOEXEC` after `socket()` and `socketpair()`. BB10 has no `SOCK_CLOEXEC`. `patches/crates/mio-1.2.6.patch` gates both on `not(target_env = "nto66bb")`, so BB10 sets `FD_CLOEXEC` with `fcntl`.

Patched crates.io crates follow the same flow as `libc`. The pristine crate comes from the Cargo registry, or `cargo fetch` from a temp dir outside the module. `scripts/prepare-crates.sh` copies it to `.work/crates/<name>-<version>` and applies the patch. `[patch.crates-io]` in `.cargo/config.toml` points at the copy. The patch takes effect only for the exact version.

`checks/crosscheck/items.py` covers `nfds_t` and the `POLL*` constants that the poll selector uses.

`checks/mio-tests` covers poll timeouts, waker (cross-thread, coalescing), TCP accept bursts, non-blocking connect (success and refused), a single-thread echo loop with 8 clients x 64 KiB and partial writes, peer close, reregister and deregister, UDP, Unix stream / pair / datagram, a 1 MiB pipe, `SourceFd`, registration from another thread during `poll()`, and `FD_CLOEXEC` + `O_NONBLOCK` on every fd mio creates.

## tokio

Added after the first version, at the user's request. `tokio` 1.54.2 with `full` builds once `socket2` 0.6.7 is patched. tokio, `signal-hook-registry` and the other crates need no change.

`patches/crates/socket2-0.6.7.patch`, gated on `target_env = "nto66bb"`:

| socket2 code | BB10 change |
| --- | --- |
| `KEEPALIVE_TIME = TCP_KEEPIDLE` | Use `TCP_KEEPALIVE` (0x04), like `nto70` / `nto71`; io-pkt has no `TCP_KEEPIDLE` / `KEEPINTVL` / `KEEPCNT` |
| `Type::cloexec` / `_cloexec` OR `SOCK_CLOEXEC` | Not built for BB10; `set_common_flags` already sets `FD_CLOEXEC` with `fcntl` on nto |
| `try_clone` uses `F_DUPFD_CLOEXEC` | `F_DUPFD`, then `F_SETFD FD_CLOEXEC` (closes the new fd on failure) |

`checks/tokio-tests` covers current-thread and multi-thread runtimes, `spawn_blocking` / `block_in_place`, timers (sleep, interval, timeout, 500 concurrent timers), mpsc / oneshot / broadcast / watch, Mutex / RwLock / Notify / Semaphore / Barrier, `select!`, abort, `task_local!`, a TCP echo with 100 concurrent clients, split halves, `TcpSocket` options and `try_read`, refused connects, UDP, Unix stream / pair / datagram, `lookup_host`, `duplex` + `lines`, `tokio::fs`, `tokio::process` (output, stdin pipe, 20 concurrent children reaped through SIGCHLD, kill, `kill_on_drop`), `signal::unix` (SIGUSR1), and the three patched `socket2` paths.

BB10 `/tmp` is `/dev/shmem`: `mkdir` / `rmdir` fail, directories exist only implicitly through file paths, atime equals mtime. Directory tests use `$HOME`.

## ring and rustls

Added after the first version, at the user's request. `ring` 0.17.14 is the only crate that needs a change. `rustls` 0.23.49 (features `ring`, `std`, `tls12`) and `tokio-rustls` 0.26.6 build as is.

`patches/crates/ring-0.17.14.patch`:

| ring code | BB10 change |
| --- | --- |
| `build.rs` `ASM_TARGETS` (arm only for `LINUX_ABI` and `horizon`) | Add `nto` / arm with perlasm `linux32`. ring's arm Rust and C code call the assembly unconditionally (`bn_mul_mont_nohw`, ...), so a C-only build does not link |
| `rand.rs` `SystemRandom` OS list | Add `all(target_os = "nto", target_env = "nto66bb")`: `getrandom` 0.2 reads `/dev/urandom` |
| `cpu/arm.rs` detector selection (Linux `getauxval`, else none) | New `cpu/arm/nto.rs` for `nto66bb`: NEON from the system page |

NEON detection: the target is built with `-neon`, so without a runtime detector ring runs only its `nohw` paths. QNX has no `getauxval`. `cpu/arm/nto.rs` reads `_syspage_ptr` (exported by `libc.so.3`). It finds the `cpuinfo` section at `syspage_entry` +24 (`entry_off`, `entry_size`; `num_cpu` at +6), and reports `Neon` only if `ARM_CPU_FLAG_NEON` (0x40) is set in `flags` (+8) of every 32-byte `cpuinfo_entry`. ring then sets `neon_available` for its C and assembly. `checks/libc-layout.c` asserts these offsets against the SDK headers. On the Q10 both cores report `cpu=0x511f04d4` (Krait), 1512 MHz, `flags=0xc000067e`. `RING_BB10_NEON=0` turns detection off; tests use it for A/B checks, and it is the escape hatch if a kernel does not preserve NEON state.

cc-rs configuration (`.cargo/config.toml` `[env]`): `CC_armv7_unknown_nto_bb10` = `scripts/bb10-cc.sh`, `AR_armv7_unknown_nto_bb10` = `scripts/bb10-ar.sh`, `CFLAGS_armv7_unknown_nto_bb10` = `-O2 -fPIC -ffunction-sections -fdata-sections`, and `CRATE_CC_NO_DEFAULTS=1`. cc-rs 1.15 adds a qcc `-V<target>` flag for every nto target and has no value for arm, so without the last one it stops with "Unknown architecture for Neutrino QNX: arm". `scripts/bb10-tool.sh` runs the tool on the host, or in the toolchain image with `$HOME` mounted at the same path, so cc-rs's absolute paths keep working.

`checks/tls-tests` (16 tests):

- ring known answers: SHA-256 / 384 / 512 (including the 1,000,000 × 'a' vector), HMAC (RFC 4231), HKDF (RFC 5869), PBKDF2 (RFC 6070), AES-GCM (NIST), Ed25519 (RFC 8032).
- ring round trips: AEAD at block-boundary lengths with tamper and AAD checks, ECDSA P-256 / P-384, RSA-2048 PKCS#1 and PSS with an OpenSSL key, X25519 / P-256 / P-384 ECDH, `SystemRandom` distribution.
- NEON: outputs of AES-GCM, ChaCha20-Poly1305 and SHA-2 at about 300 lengths hash the same with NEON and with `RING_BB10_NEON=0`, and AES-GCM is at least 2× faster with NEON (measured 3–5×). 8 crypto threads next to 4 VFP threads on 2 cores all match a single-threaded reference, so NEON state survives context switches.
- rustls in memory: every TLS 1.3 suite × X25519 / P-256 / P-384; every TLS 1.2 ECDHE-ECDSA and ECDHE-RSA suite; mutual TLS; stateful and ticket resumption on 1.2 and 1.3. Rejections: an untrusted root, a wrong name, no common version, a tampered record.
- tokio-rustls: 20 mutual-TLS clients over TCP; one HTTPS request to example.com with `webpki-roots` (skipped, exit 77, when the device has no route out).

## Sample binary contract

Crate: `sample/`. Source: `sample/src/main.rs`.

The program is a normal Rust `std` binary. `main` writes exactly one line to stdout:

```text
rust-std-bb10: ok
```

Then it returns from `main` and the process exits 0. No files, sockets, threads, or device APIs.

`scripts/build-sample.sh`:

1. Runs `scripts/prepare-std.sh`.
2. Builds `sample` with nightly `build-std` and the custom target.
3. Uses `ghcr.io/xiazy/blackberry10-toolchain` and `bb10-cc` for the link.
4. Writes `dist/hello-std`.

`file dist/hello-std` reports an ARM executable. The sample crate does not depend on Zalo10.

## Q10 run check

```mermaid
sequenceDiagram
  participant Host as scripts/run-q10.sh
  participant Q10 as BB10.3.3 Q10
  Host->>Q10: SSH copy dist/hello-std
  Host->>Q10: chmod and run hello-std
  Q10-->>Host: stdout rust-std-bb10: ok
  Q10-->>Host: exit 0
```

`scripts/run-q10.sh` copies `dist/hello-std` to the Q10, marks it executable, runs it, and prints the device stdout on the host. Success is that stdout containing `rust-std-bb10: ok` and a zero exit.

SSH uses the Q10 development session: host `Q10_HOST` default `169.254.0.1`, user `devuser`, key `Q10_KEY` default `~/.ssh/bb10_q10`, legacy `ssh-rsa` / SHA-1 algorithms. Destination path on device: `/tmp/hello-std`. If SSH is down, the step stops as blocked. No BAR install and no OS change.

## Toolchain

| Piece | Value |
| --- | --- |
| Device | BlackBerry Q10, BB10 10.3.3, QNX, ARM EABI5, soft-float |
| Sysroot | NDK 10.3.1 |
| C driver | `bb10-cc` |
| Image | `ghcr.io/xiazy/blackberry10-toolchain` |
| Rust | nightly + `rust-src` + `cargo -Zbuild-std=std,panic_abort` |
| Target file | `targets/armv7-unknown-nto-bb10.json` |

Pin the nightly used for a given build. Custom target JSON is unstable across rustc versions.
