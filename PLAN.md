# PLAN

project: rust-std-bb10
status: accepted

## Goal

Ship an independent BB10.3.3 module that other developers can reuse to build and run a Rust `std` binary on a BlackBerry Q10.

The first version starts the `std` port: a custom target plus ARM `libc` for QNX nto. It also includes only the `std` pieces required for that binary to start and exit on the device. The module is not tied to the Zalo10 app.

Research source: `~/Documents/BB10/zalo10-build/RUST-STD-BB10.md`.

A developer using the module follows this path:

```mermaid
flowchart TD
  dev[Other developer] --> module[rust-std-bb10 module]
  module --> target[armv7-unknown-nto-bb10.json]
  module --> libc[libc ARM nto]
  module --> stdmin[minimum std sys]
  target --> build[nightly cargo plus bb10-cc]
  libc --> build
  stdmin --> build
  build --> bin[Rust std binary]
  bin --> q10[BB10.3.3 Q10]
```

## Users

Other BB10 developers. Their job is to take this module, build a Rust `std` program for BB10.3.3, copy the binary to a Q10, and run it.

## Done criteria

- The module lives in this folder and can be used without the Zalo10 app sources.
- It provides the custom target `armv7-unknown-nto-bb10.json` and ARM `libc` support for QNX nto on BB10.3.3.
- A sample Rust `std` binary builds with that target and the existing BB10 toolchain (`bb10-cc` / NDK 10.3.1).
- That binary runs on a BB10.3.3 Q10, produces a visible result, and exits.
- A short README lets another developer rebuild the sample from this module.

## Out of scope

- Zalo10, Cascades, QML, and any app-specific integration
- `no_std`-only product path, and the WASM / wasm2c path
- Crate ports after `std`: `getrandom`, `mio`, tokio, `ring`, rustls, `zstd-sys`
- Full `libc-test` and the full Rust `std` test suite
- Forking and packaging a full `rust-lang/rust` distribution, unless the lighter nightly + `build-std` path cannot produce the sample binary
- Upgrading QNX or the device OS

## Constraints

- Target device: BlackBerry Q10, BB10 10.3.3, QNX, ARM EABI5, soft-float
- Sysroot: NDK 10.3.1. Toolchain flags match `bb10-cc`: armv7, cortex-a9, vfpv3-d16, softfp, no unaligned access
- BB10 has no ELF TLS: `has-thread-local` is false. Panic strategy is abort
- Code in this folder is a standalone module for BB10.3.3, reusable outside Zalo10
- Keep the first version small enough for 3 to 8 steps
- Start with target + ARM `libc`. Add only the `std` work required for the sample binary to run
