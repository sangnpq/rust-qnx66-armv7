# Ghi chú: Port Rust `std` cho QNX 6.6 (BlackBerry 10.3.3) — vá crate `libc`

> Tổng hợp từ buổi trao đổi về khả năng viết lib Rust chạy trên BB10/QNX 6.6, bắt đầu từ việc phân tích repo Trellis.
> **Cập nhật 2026-12-20:** đối chiếu với dự án `rust-std-bb10` (thư mục này). Các mục 4–8 đã sửa theo cách dự án thực sự làm; chi tiết chuẩn nằm ở `DESIGN.md` và `README.md`.

---

## 1. Bối cảnh ban đầu

- BB10 chạy **QNX Neutrino 6.6**, kiến trúc **ARMv7** (EABI5, soft-float), build gốc dùng GCC 4.x (BlackBerry NDK).
- Rust chính thức (target `nto-qnx`, Tier 3) chỉ hỗ trợ **QNX 7.0 / 7.1 / 8.0**, và chỉ cho **x86_64 / AArch64** — không có ARMv7, không có QNX 6.6.
- BB10 đã **End of Life từ 4/1/2022**; kênh tải chính thức `developer.blackberry.com/native/download` nay redirect sang trang hỗ trợ chung, không còn NDK để tải.
- Thiết bị thử: **BlackBerry Q10, BB10 10.3.3**.

## 2. Hai hướng tiếp cận để chạy Rust trên QNX 6.6

| Hướng | Mô tả | Độ khó |
|---|---|---|
| **A. `no_std` + FFI static lib** | Biên dịch Rust bằng target ARM chung có sẵn, chỉ viết vài hàm `extern "C"` (panic handler, allocator gọi `malloc/free`), link bằng toolchain BB10 | Thấp |
| **B. `std` đầy đủ** | Có `std::thread`, `std::fs`, `std::net` thật sự | Trung bình–cao — cần vá crate `libc` + rà các nhánh `target_os="nto"` có sẵn trong `std` |

**Lưu ý:** trong `no_std` vẫn tạo được thread bằng cách gọi thẳng `pthread_create` qua FFI — chỉ thiếu wrapper an toàn của `std`.

→ **Quyết định: hướng B.** Dự án đã làm theo hướng này.

## 3. LLVM không phải thứ cần "port"

- LLVM backend ARMv7 (AAPCS) dùng chung cho mọi OS — không có khái niệm "port LLVM cho QNX".
- Phần "biết" về OS chỉ là metadata ABI của target (cờ linker, float ABI…) cộng crate `libc` và các nhánh `cfg` trong `std`.
- Dự án dùng `llvm-target = "armv7-none-eabi"` có sẵn, **không sửa LLVM, không build lại rustc**.

**Thông tin phụ:** Rust 1.98 (8/2026) dùng LLVM 23. Dự án được kiểm tra với `rustc 1.103.0-nightly (f80689d74 2026-12-18)`.

## 4. Kiến trúc 4 lớp — chỗ nào sửa, chỗ nào không

```
Rust source (.rs)
      │
      ▼
1. rustc front-end        ← KHÔNG sửa (dùng nightly có sẵn)
      │
      ▼
2. LLVM backend (ARMv7)   ← KHÔNG sửa
      │                     target mô tả bằng JSON: targets/armv7-unknown-nto-bb10.json
      ▼
3. libstd + crate `libc`  ← SỬA bằng 2 file patch, áp vào bản copy rust-src của nightly
      │
      ▼
4. Linker/driver          ← bb10-cc (NDK 10.3.1), qua scripts/bb10-linker.sh
```

### Custom target (`targets/armv7-unknown-nto-bb10.json`)

- `os = "nto"`, `env = "nto66bb"` (**không phải** `qnx660` như dự định ban đầu) → giữ `cfg(target_os="nto")`, tắt các nhánh `nto70/nto71`.
- `cpu = cortex-a9`, `features = +v7,+vfp3d16,-neon,+strict-align`, `llvm-floatabi = soft` (tương đương `-mfloat-abi=softfp` của `bb10-cc`; **không** dùng `hard`).
- `has-thread-local = false`: BB10 không có ELF TLS (`__tls_get_addr`, `__aeabi_read_tp`, `__emutls_get_address` đều vắng) → `thread_local!` dùng `pthread_key_*`.
- `panic-strategy = abort`.
- Custom target JSON cần `-Zunstable-options` (rustc) và `-Zjson-target-spec` (Cargo); phải pin nightly vì định dạng JSON không ổn định.

### Lớp 3 — các điểm `nto` trong `std` (đường dẫn theo nightly hiện tại)

Hỗ trợ QNX trong `std` là các khối `#[cfg(target_os = "nto")]` rải rác trong code Unix dùng chung:

- `library/std/src/sys/thread/unix.rs` — tên thread dùng `libc::_NTO_THREAD_NAME_MAX`; số CPU qua `libc::_syspage_ptr`
- `library/std/src/sys/paths/unix.rs` — `current_exe()` đọc `/proc/self/exefile`
- `library/std/src/sys/fs/unix.rs` — `stat`, `link`/`linkat`
- `library/std/src/sys/net/connection/socket/unix.rs` — `SOCK_CLOEXEC`

(Ghi chú cũ ghi `sys/pal/unix/thread.rs` và `sys/pal/unix/os.rs` — các file này đã được tách/chuyển trong nightly mới.)

Phần còn lại (open/read/write/mmap/pthread…) là POSIX chuẩn, `std` đã xử lý sẵn cho nto: errno qua `__get_errno_ptr`, random từ `/dev/urandom`, `pipe` không cần `pipe2`, `accept` không cần `accept4`, không dùng `sigaltstack`.

**Cảnh báo (tài liệu rustc):** libc QNX không giữ ABI tương thích giữa các phiên bản → phải có nhánh riêng cho 6.6, không dùng thẳng định nghĩa của 7.x.

## 5. Cách vá thực tế

### Khác với kế hoạch ban đầu

| Kế hoạch ban đầu | Dự án làm |
|---|---|
| Fork `rust-lang/libc`, sửa `src/unix/nto/mod.rs` | Không fork. Vá bản `libc 0.2.191` vendored trong `rust-src` của nightly bằng `patches/libc-arm-nto.patch` |
| `[patch.crates-io]` trong `Cargo.toml` của `rust-lang/rust` | `[patch.crates-io]` trong `.cargo/config.toml`, trỏ tới `.work/rust-src/library/vendor/libc-0.2.191` |
| Thêm target spec vào `rustc_target`, chạy `./x build` | Custom target JSON + `cargo +nightly -Zbuild-std=std,panic_abort` |
| Linker `qcc` | `bb10-cc` (host hoặc Docker `ghcr.io/xiazy/blackberry10-toolchain`) |

### `patches/libc-arm-nto.patch` (nguồn chuẩn của arch: `libc/arm.rs`)

- Thêm `src/unix/nto/arch/arm.rs` và nhánh `target_arch = "arm"` trong `arch/mod.rs` (bản gốc `panic!` với mọi arch ngoài x86_64/aarch64).
- Type 32-bit: `time_t = u32`, `off_t = i32`, `ino_t = u32`, `blkcnt_t`, `fsblkcnt_t`, `fsfilcnt_t` 32-bit, `wchar_t = u32`, `RLIM_INFINITY = 0x7fffffff`.
- Struct riêng: `stat` (72 byte, có `st_mtime/st_atime/st_ctime`, không có `st_mtim`), `dirent`, `flock`, `dl_phdr_info` (Elf32), `mcontext_t` (`ARM_CPU_REGISTERS` + `ARM_FPU_REGISTERS`), `stack_t`, `jmp_buf`.
- Bỏ `SOCK_CLOEXEC` (không có trong `sys/socket.h` của BB10).
- Không khai báo các hàm `libc.so.3` không export: `openat`, `fstatat`, `linkat`, `mkdirat`, `renameat`, `unlinkat` (cùng nhóm cần tránh: `getrandom`, `getentropy`, `pipe2`, `dup3`, `accept4`, `sigaltstack`, `pthread_getattr_np`, `memmem`…).
- Không link `libregex`; dùng nhóm network `io_pkt` như QNX 7.0/7.1. Hàm socket nằm ở `libsocket.so.3` (linker wrapper thêm `-lsocket`).

### `patches/std-bb10.patch` (mức tối thiểu để chạy, in, thoát)

- `os/nto/fs.rs` và `sys/fs/unix.rs`: đọc thời gian từ `st_mtime/st_atime/st_ctime` (nano giây = 0).
- `sys/fs/unix.rs`: dùng `link` thay `linkat` cho `nto66bb`.
- `sys/net/connection/socket/unix.rs`: không OR `SOCK_CLOEXEC`, tạo socket rồi `fcntl(FD_CLOEXEC)`.
- `sys/pal/unix/time.rs`: `TIMESPEC_MAX_CAPPED` dùng `time_t`/`c_long` thay vì `i64`.
- `backtrace/libunwind.rs`: loại ARM nto khỏi nhánh `_Unwind_GetIP` extern.

### Quy trình build

```bash
bash scripts/build-sample.sh   # prepare-std.sh → cargo build-std → bb10-cc → dist/hello-std
bash scripts/run-q10.sh        # SSH copy sang Q10 /tmp/hello-std và chạy
```

`scripts/prepare-std.sh` copy `rust-src` của nightly vào `.work/rust-src`, áp 2 patch, rồi symlink sysroot `rust-src` sang bản đã vá.

## 6. Nguồn header QNX 6.6

- **Đã dùng:** header + sysroot **NDK 10.3.1** trong Docker image `ghcr.io/xiazy/blackberry10-toolchain` (lệnh `bb10-cc`). Không cần tài khoản myQNX.
- Kiểm tra layout: `checks/libc-layout.c` dùng `static assert` cho `sizeof`/`offsetof`, compile bằng `bb10-cc`.
- **Dự phòng (chưa cần):** QNX SDP 6.6 qua myQNX → Download Center → Legacy Products; header ở `/root/qnx660/target/qnx6/usr/include/`. Lưu ý license tại `<nơi cài>/install/qnx-sdp/6.6/`.
- Kênh BB10 NDK chính thức (`developer.blackberry.com`) đã chết.

## 7. Nguồn phụ đã tìm được (archive.org)

Item **`archive.org/details/native-SDK-for-blackberry10`** (upload 31/12/2021): chỉ có shell cài Momentics IDE, sample app, plugin Photoshop/Visual Studio, và bản lưu trang web cũ — **không có NDK/header**. Không dùng.

## 8. Trạng thái

### Đã xong (theo `.work/STATUS.md` và `.work/reports/`)

- [x] Lấy header thật (NDK 10.3.1 qua Docker thay cho QNX SDP 6.6).
- [x] Đối chiếu và kiểm tra layout: `stat`, `dirent`, `timespec`, `mcontext_t`, `ucontext_t`, `stack_t`, `jmp_buf`, `char`/`long`/`wchar_t`/`time_t`/`off_t`/`ino_t`/`pthread_t`, `EAGAIN/EINVAL/ENOTSUP`, không có `SOCK_CLOEXEC`.
- [x] Nhánh `libc` riêng cho BB10 (`target_env = "nto66bb"`).
- [x] Custom target ARMv7 (JSON, không sửa `rustc_target`).
- [x] Build `core` + `alloc` + `std` bằng `-Zbuild-std`; `dist/hello-std` là ELF 32-bit ARM, interpreter `/usr/lib/ldqnx.so.2`.
- [x] Chạy trên Q10: in `rust-std-bb10: ok`, thoát mã 0.

### Còn hở

- [x] **Đã thêm kiểm tra (2026-12-20):** `checks/libc-layout.c` nay assert thêm `pthread_*`, `sigset_t`/`sigaction`, `sockaddr*`, `msghdr`, `addrinfo` và ~90 hằng `O_*`/`F_*`/`SO_*`/errno. `scripts/check-libc-crosscheck.sh` so 134 mục giữa header và libc Rust đã vá. Lần chạy đầu: **127 khớp, 7 lệch** (đã sửa hết, xem dưới):

  | Mục | Header BB10 | libc Rust | Ảnh hưởng |
  |---|---|---|---|
  | `F_DUPFD_CLOEXEC` | không có | 5 | **Lỗi runtime:** `OwnedFd/File/TcpStream::try_clone()` gọi `fcntl(fd, 5, 3)` (`std/src/os/fd/owned.rs`) |
  | `F_GETLK` / `F_SETLK` / `F_SETLKW` | 14 / 6 / 7 | 114 / 106 / 107 | Giá trị 1xx là bản 64-bit offset; `flock` của ta là 32-bit → sai cặp |
  | `O_ACCMODE` | 3 | 7 | `std` dùng khi lọc `custom_flags` và đọc mode của fd |
  | `sizeof(pthread_attr_t)` | 76 | 100 | Rust lớn hơn nên không tràn, nhưng không khớp ABI |
  | `AT_FDCWD` | không có | -100 | Chỉ dùng với hàm `*at` (đã tắt); `fchmodat` vẫn còn trong nhánh nto của `std` |

- [x] **Đã sửa 7 chỗ lệch (2026-12-20)**, crosscheck nay **0 lệch**:
  - `libc-arm-nto.patch`: `pthread_attr_t` 76 byte; `O_ACCMODE = 3`; `F_SETLK/SETLKW/GETLK/ALLOCSP/FREESP = 6/7/14/10/11`; bỏ `F_DUPFD_CLOEXEC`, `AT_FDCWD` và các hàm `fchmodat`, `fchownat`, `symlinkat`, `readlinkat`, `faccessat`, `mkfifoat`, `mknodat`, `utimensat` (đã xác nhận bằng `llvm-nm`: `libc.so.3` không export hàm `*at` nào).
  - `std-bb10.patch`: `try_clone` dùng `F_DUPFD` rồi `F_SETFD FD_CLOEXEC`; `set_permissions_nofollow` bỏ nhánh `fchmodat`, dùng fallback `open(O_NOFOLLOW)` + `fchmod`; `fs::set_times` theo đường dẫn: xem mục giả lập `utimes` bên dưới.
- [x] **Đã thử trên Q10:** binary thử nghiệm dùng `File::try_clone`, `fs::metadata/set_permissions/read_dir/remove_file`, `thread::spawn/join`, `TcpListener::bind/accept`, `TcpStream::connect/try_clone` → in `linktest: ok 42`, exit 0. Cả 78 symbol động đều có trong `libc.so.3`, `libm.so.2`, `libsocket.so.3`. `dist/hello-std` build lại vẫn in `rust-std-bb10: ok`.
- [x] **`set_times` giả lập bằng `utimes` (2026-12-20):** `libc.so.3` không có `futimens`/`utimensat`, nhưng có `utimes`, `iofdinfo`, `fstat`.
  - `File::set_times` / `set_modified`: `fstat` → `iofdinfo(fd)` lấy đường dẫn → `utimes`. Thời gian không được đặt (vd chỉ đặt mtime) giữ giá trị hiện tại từ `fstat`.
  - `fs::set_times(path)`: `stat` → `utimes`. `fs::set_times_nofollow` trả `Unsupported` (BB10 không có `lutimes`).
  - libc: khai báo `iofdinfo`; bỏ khai báo `futimens` cho `nto66bb`.
  - Giới hạn: độ chính xác micro giây (thực tế `struct stat` của BB10 chỉ lưu giây); `File::set_times` cần fd còn đường dẫn hợp lệ (file đã bị xoá/đổi tên sau khi mở thì `utimes` có thể lỗi hoặc tác động lên file mới cùng tên).
  - Đã thử trên Q10 (`$HOME`, qnx6fs): đặt cả hai, chỉ mtime, chỉ atime theo đường dẫn, `set_modified`, `nofollow` → đều đúng. **Lưu ý:** `/tmp` trên BB10 là RAM fs, không giữ atime riêng (atime luôn = mtime, kể cả với `touch -a` của hệ thống) — đó là đặc điểm của máy, không phải lỗi port.
- [x] **Bộ test runtime chạy thật trên Q10 (2026-12-20):** `checks/std-tests` + `scripts/run-std-tests.sh`. **43/43 PASS**, cả chế độ mỗi test một tiến trình con lẫn `--inline`:
  - thread: spawn/join, tên thread, `stack_size` 512 KiB, scoped, `thread_local!` + destructor (qua `pthread_key_*`), park/unpark, sleep/`Instant`, `available_parallelism` (= 2 trên Q10), 4×64 thread.
  - sync: `Mutex`, `RwLock`, `Condvar` (kể cả `wait_timeout` và timeout `Duration::MAX`), `Barrier`, `mpsc`/`sync_channel`, `AtomicU64` (ldrexd/strexd), `OnceLock`/`LazyLock`.
  - TCP: echo 64 KiB, 16 client song song, địa chỉ local/peer, shutdown/EOF, `try_clone` (kiểm tra `FD_CLOEXEC`), nodelay/ttl/write timeout, read timeout, nonblocking, peek, connection refused, `connect_timeout`, IPv6 loopback `[::1]`.
  - UDP: send_to/recv_from, peek, datagram 8 KiB, connected, try_clone, broadcast/multicast/ttl, nonblocking, read timeout.
  - DNS: địa chỉ số; `localhost` → `[::1]:80, 127.0.0.1:80`; host `.invalid` trả lỗi đúng.
  - Unix socket: stream có đường dẫn, `UnixStream::pair`, datagram có đường dẫn + pair.
  - process: output/stderr/env, pipe stdin 20 KB qua `cat`, exit code, `NotFound`, `kill` → SIGKILL, `current_exe` (`/proc/self/exefile`).
  - Bộ test không lộ thêm lỗi port nào. Lỗi duy nhất ở lần chạy đầu là do test gọi `/bin/sleep`; BB10 để `sleep` trong `/usr/bin` (shell của máy cũng không có `head`, `tr`).
- [x] Crosscheck tự phát hiện hằng mà libc Rust không có (đọc lỗi `cannot find value` của rustc, rồi build lại với các hằng đó là MISSING); bỏ danh sách `RUST_MISSING` viết tay. Đã thử: thêm lại `AT_FDCWD` vào libc Rust → crosscheck báo `DIFF AT_FDCWD` và exit 1.
- [x] Đã dọn alias/hằng không dùng trong `libc/arm.rs`: `bb10_c_char`, `bb10_pthread_t`, `bb10_pthread_key_t`, `BB10_ERRNO_GETTER`.
- [x] Sau khi dọn: build lại từ đầu, crosscheck 0 lệch, `hello-std` OK, `std-tests` 43/43 trên Q10.
- [x] **getrandom (2026-12-20):** `getrandom` 0.2.17 / 0.3.4 / 0.4.4 và `rand` 0.9 chạy được **không cần vá**: với `target_os = "nto"` cả ba dùng backend `use_file` (`open("/dev/urandom", O_CLOEXEC)` một lần, giữ fd, `read`; errno qua `__get_errno_ptr`), các hàm đều có trong `libc.so.3`. Điều kiện: crate phải dùng libc đã vá (`[patch.crates-io]`); nếu một dependency đòi libc > 0.2.191, Cargo bỏ qua patch → libc crates.io báo `Unsupported arch`.
  - `checks/getrandom-tests` + `scripts/run-getrandom-tests.sh`: **15/15 PASS** trên Q10 (kích thước 0 B–1 MiB, `fill_uninit`, `u32/u64`, 16 thread cùng gọi lần đầu, fd được giữ lại 1 cái mỗi bản và có `FD_CLOEXEC`, phân bố byte, 10 000 giá trị không trùng, `rand::rng`, `StdRng::from_os_rng`, `OsRng`).
  - `/dev/urandom` trên Q10 chỉ ~1,1 MiB/s → dùng cho seed/khoá; dữ liệu ngẫu nhiên số lượng lớn nên dùng generator đã seed (`rand::rng()`).
  - Kèm theo: sửa cảnh báo `SEM_FAILED` (literal 64-bit tràn `usize` trên ARM) trong libc patch; tách `scripts/run-check-q10.sh` dùng chung cho các bộ test.
- [x] **mio (2026-12-20):** mio 1.2.6 đã có sẵn nhánh nto (selector `poll(2)`, waker bằng pipe, `pipe`/`accept` + `fcntl`). Chỉ hỏng ở close-on-exec: với nto, mio OR `SOCK_CLOEXEC` vào `socket()` (BB10 không có → lỗi compile) và bỏ qua `FD_CLOEXEC` sau `socket()`/`socketpair()`.
  - `patches/crates/mio-1.2.6.patch`: với `nto66bb` không dùng `SOCK_CLOEXEC`, đặt `FD_CLOEXEC` bằng `fcntl` cho `socket()` và `socketpair()`.
  - Cơ chế vá crate crates.io mới: `scripts/prepare-crates.sh` (gọi từ `prepare-std.sh`) lấy bản gốc từ registry (hoặc `cargo fetch` từ thư mục tạm ngoài dự án), chép vào `.work/crates/`, áp patch; `.cargo/config.toml` thêm `mio = { path = ".work/crates/mio-1.2.6" }`. Patch chỉ có hiệu lực với đúng phiên bản 1.2.6.
  - Crosscheck thêm `nfds_t` và các hằng `POLL*` → 142 mục, 0 lệch.
  - `checks/mio-tests` + `scripts/run-mio-tests.sh`: **16/16 PASS** trên Q10 (poll timeout, waker, accept burst, connect không chặn + refused, event loop echo 8×64 KiB, peer close, reregister/deregister, UDP, Unix stream/pair/datagram, pipe 1 MiB, `SourceFd`, đăng ký từ thread khác khi đang `poll()` (~105 ms), mọi fd có `FD_CLOEXEC` + `O_NONBLOCK`).
  - Lưu ý: crates.io đã có libc 0.2.192; dependency nào đòi ≥ 0.2.192 sẽ làm Cargo bỏ qua libc đã vá.
- [x] **tokio (2026-12-20):** tokio 1.54.2 `full` chạy được, **bản thân tokio không cần vá**. Chỗ hỏng nằm ở `socket2` 0.6.7 (tokio dùng nội bộ): 3 lỗi compile vì BB10 không có `TCP_KEEPIDLE`, `SOCK_CLOEXEC`, `F_DUPFD_CLOEXEC`.
  - `patches/crates/socket2-0.6.7.patch`: keepalive dùng `TCP_KEEPALIVE` (như QNX 7.0/7.1, io-pkt); không OR `SOCK_CLOEXEC` (FD_CLOEXEC đã đặt bằng `fcntl`); `try_clone` dùng `F_DUPFD` + `FD_CLOEXEC`. `.cargo/config.toml` thêm `socket2 = { path = ".work/crates/socket2-0.6.7" }`.
  - `checks/tokio-tests` + `scripts/run-tokio-tests.sh`: **21/21 PASS** trên Q10 (runtime current-thread / multi-thread với 4 worker, `spawn_blocking`, `block_in_place`, timer, mọi kênh và khoá của `tokio::sync`, `select!`, abort, `task_local!`, TCP echo 100 client đồng thời, `TcpSocket`, UDP, Unix socket, `lookup_host`, `tokio::fs`, `tokio::process` (20 tiến trình con được thu hồi qua SIGCHLD trong ~315 ms), `signal::unix` SIGUSR1, cùng 3 đường đã vá trong socket2).
  - **Phát hiện về BB10:** `/tmp` là symlink sang `/dev/shmem` — `mkdir`/`rmdir` luôn lỗi, thư mục chỉ tồn tại ngầm khi có file bên trong, atime = mtime. `std` chạy đúng trên `$HOME` (qnx6fs). Test thư mục dùng `$HOME`. Máy cũng không có lệnh `rmdir`, `head`, `tr`.
- [x] **ring + rustls (2026-12-20):** `ring` 0.17.14 cần vá; `rustls` 0.23.49 (provider ring) và `tokio-rustls` 0.26.6 không cần.
  - cc-rs 1.15 dừng với lỗi "Unknown architecture for Neutrino QNX: arm", vì nó thêm cờ qcc `-V` cho mọi target nto. Cách xử lý: `.cargo/config.toml` `[env]` trỏ `CC_/AR_armv7_unknown_nto_bb10` tới `scripts/bb10-cc.sh` / `bb10-ar.sh` (bb10-cc / llvm-ar, chạy trong Docker nếu máy host không có), đặt `CRATE_CC_NO_DEFAULTS=1` và tự truyền `CFLAGS_armv7_unknown_nto_bb10`. Lưu ý: `CRATE_CC_NO_DEFAULTS` không tách theo target nên cũng áp dụng cho build C của host.
  - `patches/crates/ring-0.17.14.patch`: (1) `build.rs` thêm `nto`/arm vào `ASM_TARGETS` (perlasm `linux32`). Trên arm, ring luôn gọi asm nên build chỉ có C sẽ không link được (`bn_mul_mont_nohw` undefined). (2) `SystemRandom` dùng getrandom 0.2 (`/dev/urandom`) cho `nto66bb`.
  - `checks/tls-tests` + `scripts/run-tls-tests.sh`: **14/14 PASS** trên Q10. Gồm vector chuẩn RFC/NIST cho SHA-2, HMAC, HKDF, PBKDF2, AES-GCM, Ed25519; ECDSA/RSA/ECDH; mọi cipher suite TLS 1.3 × X25519/P-256/P-384; mọi suite TLS 1.2 ECDHE; mTLS; resumption có và không có ticket; từ chối root lạ, sai tên, record bị sửa; tokio-rustls với 20 client mTLS qua TCP; **HTTPS thật tới example.com** (TLS 1.3, `webpki-roots`, "HTTP/1.1 200 OK").
  - Hiệu năng trước khi có bộ dò NEON: AES-GCM khoảng 6.8 MiB/s, ChaCha20-Poly1305 khoảng 29 MiB/s, SHA-256 khoảng 55 MiB/s, handshake TLS 1.3 X25519 khoảng 30 ms, RSA-2048 ký 32 ms / xác minh 1 ms.
  - Chứng chỉ test: `checks/tls-tests/certs/gen.sh` (CA, server EC, server RSA, client, CA lạ; hạn 100 năm; khoá chỉ dùng để test).
- [x] **Dò NEON cho ring (2026-12-20):** thêm `src/cpu/arm/nto.rs` vào `ring-0.17.14.patch`. Bộ dò đọc `_syspage_ptr` → mục `cpuinfo` (offset 24, `num_cpu` ở offset 6, mỗi `cpuinfo_entry` 32 byte, `flags` ở offset 8) và chỉ báo NEON khi mọi lõi đều có `ARM_CPU_FLAG_NEON` (0x40). Q10: 2 lõi Krait `0x511f04d4`, 1512 MHz, `flags=0xc000067e`. `checks/libc-layout.c` assert các offset này theo header SDK (đã thử negative). Đặt `RING_BB10_NEON=0` để tắt.
  - Sau khi bật: AES-128-GCM 6.8 → 28 MiB/s, ChaCha20 29 → 50, SHA-256 55 → 100, bulk TLS 1.3 2.5 → 14 MiB/s, handshake X25519 30 → 27 ms.
  - 2 test mới (tls-tests giờ **16/16 PASS**): kết quả NEON và nohw giống nhau từng byte trên khoảng 300 độ dài, AES nhanh hơn 3–5 lần; 8 luồng crypto chạy cùng 4 luồng VFP trên 2 lõi vẫn khớp bản tham chiếu → kernel giữ đúng trạng thái NEON khi chuyển ngữ cảnh.
- [x] **Đưa lên GitHub (2026-12-20):** repo `sangnpq/rust-qnx66-armv7` (public, object format **SHA-256**; repo local đã được tạo lại ở SHA-256 để push được). Commit dùng danh tính `sangnpq` (email noreply), đặt trong git config riêng của repo. `.gitignore` bỏ qua `.work/`, `dist/`, `target/`; các `Cargo.lock` được giữ lại có chủ đích để cố định đúng phiên bản mà các patch áp vào.
- [x] **GitHub flow:** `main` được bảo vệ (không push thẳng, không force push, không xoá, áp dụng cả admin; PR không cần approve nhưng phải resolve hết comment). Hook `.githooks/pre-push` chặn push vào `main` ngay ở local (bật bằng `git config core.hooksPath .githooks`). Tài khoản gh đang active là `sangnh2021`, không có quyền trên repo; dùng `GH_TOKEN=$(gh auth token --user sangnpq)`.
- [x] **Bàn giao phiên làm việc:** `CLAUDE.md` tóm tắt trạng thái, môi trường (Docker, SSH tới Q10), lệnh build/test, cách sửa patch, các bẫy của Cargo, đặc điểm BB10 và quy trình git. Phiên mới nên đọc file này trước.
- [ ] Ngoài phạm vi bản đầu (PLAN.md loại ra, chưa làm): `zstd-sys`, `libc-test` đầy đủ, `aws-lc-rs`.
