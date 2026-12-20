# CLAUDE.md

Context for a new working session on this repository. Read this first, then `README.md` (how to use), `DESIGN.md` (why each patch exists), and `rust-qnx66-bb10-porting-notes.md` (history and findings, in Vietnamese).

## What this is

Rust `std` for BlackBerry 10.3.3 (QNX Neutrino 6.6, ARMv7 softfp), run on a BlackBerry Q10. A custom target plus patched `libc` / `std` from nightly `rust-src`, built with `-Zbuild-std`, linked by the BB10 NDK (`bb10-cc`). Nothing in rustc or LLVM is rebuilt.

GitHub: `sangnpq/rust-qnx66-armv7` (public). The user writes in Vietnamese; answer in Vietnamese.

## Status (2026-12-20)

Done and verified on the Q10, all from a clean `.work/`:

| Layer | Patch | Q10 runtime suite |
| --- | --- | --- |
| `std` (threads, sync, fs, TCP/UDP/Unix, DNS, process) | `patches/libc-arm-nto.patch`, `patches/std-bb10.patch` | `std-tests` 43/43 |
| `getrandom` 0.2/0.3/0.4, `rand` 0.9 | none (patched libc) | `getrandom-tests` 15/15 |
| `mio` 1.2.6 | `patches/crates/mio-1.2.6.patch` | `mio-tests` 16/16 |
| `tokio` 1.54 `full` | `patches/crates/socket2-0.6.7.patch` (tokio itself unpatched) | `tokio-tests` 21/21 |
| `ring` 0.17.14 (+ NEON detection), `rustls` 0.23, `tokio-rustls` 0.26 | `patches/crates/ring-0.17.14.patch` | `tls-tests` 16/16 |

Also green: `scripts/check-libc-crosscheck.sh` (142 items, 0 differences), `scripts/run-q10.sh` (`rust-std-bb10: ok`), `checks/libc-layout.c`.

Not done (out of the first version's scope): `zstd-sys`, a full `libc-test`, `aws-lc-rs`.

## Environment

- Rust: `rustc 1.103.0-nightly (f80689d74 2026-12-18)` with `rust-src`. Always `cargo +nightly`.
- Toolchain: Docker image `ghcr.io/xiazy/blackberry10-toolchain` (`bb10-cc`, `llvm-ar`, sysroot `/opt/bb10-sdk/target/qnx6`). `scripts/bb10-tool.sh <tool> args` runs it with `$HOME` mounted at the same path, so **the working directory must be under `$HOME`** (the session scratchpad in `/tmp` does not work; use `.work/` for probes). `bb10-cc` ignores `-fsyntax-only` and tries to link; use `-c -o file.o`.
- Q10: `devuser@169.254.0.1` (USB link-local), key `~/.ssh/bb10_q10`. The device only speaks legacy SSH: copy the option set from `ssh_q10()` in `scripts/run-check-q10.sh` (`ssh-rsa`, `diffie-hellman-group14-sha1`, `aes128-ctr`, `hmac-sha1`). In zsh, pass options as an array: `O=(...); ssh "${O[@]}"`.
- Device shell: no `head`, `tr`, `rmdir`, `file`; `sleep` is `/usr/bin/sleep` (not `/bin`).

## Commands

Run from the repository root (`.cargo/config.toml` holds the target, linker, `[patch.crates-io]` and cc-rs settings).

```bash
bash scripts/prepare-std.sh            # copy rust-src to .work/, apply libc+std patches, then prepare-crates
bash scripts/prepare-crates.sh         # pristine crates.io sources -> .work/crates/<name>-<ver>, apply patches/crates/*
bash scripts/build-sample.sh           # sample/ -> dist/hello-std
bash scripts/check-libc-crosscheck.sh  # C headers vs Rust libc values, exit 1 on any difference
bash scripts/run-q10.sh                # run dist/hello-std on the Q10
bash scripts/run-std-tests.sh          # also: run-getrandom-, run-mio-, run-tokio-, run-tls-tests.sh
bash scripts/run-tls-tests.sh neon     # a filter runs only matching tests; --list lists them
```

`scripts/run-check-q10.sh <checks-dir-name> [args]` builds `checks/<name>`, copies it to `dist/` and to the Q10 `/tmp`, runs it, and returns the device exit code. Every suite runs each test in a child process (`panic = abort`); exit 77 means skipped.

Full regression, from clean, about 10 minutes:

```bash
rm -rf .work/crates sample/target && bash scripts/build-sample.sh && bash scripts/check-libc-crosscheck.sh \
  && bash scripts/run-q10.sh && for t in std getrandom mio tokio tls; do bash scripts/run-$t-tests.sh | tail -1; done
```

## Changing a patch

- **libc / std:** edit files in `.work/rust-src/library/...`, then regenerate the patch against `.work/rust-src-upstream`. The patched file lists are the `diff -ruN a/<path>` headers of each patch (`grep '^diff' patches/std-bb10.patch`). From `.work`, for each path: `diff -uN --label a/$f --label b/$f rust-src-upstream/$f rust-src/$f` (use `/dev/null` for new files), prefixed by `diff -ruN a/$f b/$f`. Verify: apply both patches to a fresh copy of upstream and `diff -r` it against `rust-src`; it must be identical. **`prepare-std.sh` wipes `.work/rust-src`**: regenerate the patch before running it.
- **crates.io crates:** copy the pristine crate from `~/.cargo/registry/src/*/<name>-<ver>` to `a/` and `b/`, edit `b/`, `diff -ruN a b > patches/crates/<name>-<ver>.patch`, add `<name> = { path = ".work/crates/<name>-<ver>" }` to `[patch.crates-io]`, run `prepare-crates.sh`.
- Gate every change on `target_env = "nto66bb"` (or `all(target_os = "nto", not(target_env = "nto66bb"))` to exclude BB10 from an existing nto arm), so other QNX targets keep upstream behavior.
- `checks/libc-layout.c` and `checks/crosscheck/items.py` hold the layout and constant checks; add to them when a patch adds or changes a value.

## Cargo pitfalls

- A `[patch.crates-io]` entry is used only when the lock resolves exactly that version. Delete a stale `checks/<name>/Cargo.lock` after adding a patch. The lock files are committed on purpose to keep these versions.
- crates.io already has libc 0.2.192. Any dependency that requires it makes Cargo ignore the patched 0.2.191.
- "patch ... was not used in the crate graph" warnings come from build-std's own resolve and are harmless.
- cc-rs adds a qcc `-V` flag for every nto target and fails for arm. `.cargo/config.toml` sets `CRATE_CC_NO_DEFAULTS=1` (not per target: it also affects host C builds) and passes `CFLAGS_armv7_unknown_nto_bb10` explicitly.

## BB10 facts that matter

- `libc.so.3` has no `*at` functions, no `futimens` / `utimensat`, no `getrandom` / `getentropy`, no `pipe2` / `accept4`. Headers have no `SOCK_CLOEXEC`, `F_DUPFD_CLOEXEC`, `AT_FDCWD`, `SA_RESTART`, `POLLRDHUP`. `File::set_times` is emulated with `iofdinfo` + `utimes`.
- Network stack is io-pkt: `TCP_KEEPALIVE` (0x04); no `TCP_KEEPIDLE` / `KEEPINTVL` / `KEEPCNT`.
- `/tmp` is a symlink to `/dev/shmem`: `mkdir` / `rmdir` fail, directories exist only through file paths, atime always equals mtime. Use `$HOME` (`/accounts/devuser`, qnx6fs) for directory or timestamp tests.
- `/dev/urandom` gives about 1.1 MiB/s. `Instant` has about 1 ms granularity. `available_parallelism` = 2.
- CPU: 2 × Krait (`0x511f04d4`), 1512 MHz, NEON. The target is `-neon`; ring finds NEON at runtime through the syspage (`RING_BB10_NEON=0` turns it off).
- SIGUSR1 = 16, SIGCHLD = 18 (QNX numbering).

## Git and GitHub

- The repository uses **SHA-256 objects** (the GitHub repo was created that way). A SHA-1 clone cannot push.
- **GitHub flow:** `main` is protected (no direct push, force push or deletion, admins included; PRs need resolved conversations, no approval). Work on a branch, push it, open a PR. Enable the local guard once per clone: `git config core.hooksPath .githooks`.
- `gh` has two accounts. The active one, `sangnh2021`, has no rights on this repo. Use the `sangnpq` token per command without switching: `GH_TOKEN=$(gh auth token --user sangnpq) gh pr create ...`.
- Commit identity for this repo is set in the local git config: `sangnpq <48087104+sangnpq@users.noreply.github.com>`. Do not commit with the global (work) identity.
- Never commit `.work/`, `dist/`, `target/` (ignored). The `.key` files in `checks/tls-tests/certs/` are test-only and committed on purpose (`gen.sh` regenerates them).
