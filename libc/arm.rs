//! Definitions specific to QNX nto on ARM (BB10.3.3 / QNX 6.6).
//!
//! This module applies to:
//!
//! * `armv7-unknown-nto-bb10` (`target_env = "nto66bb"`)
//!
//! Layouts match NDK 10.3.1 headers compiled by `bb10-cc` with default flags.

use crate::prelude::*;

// BB10 ARM `char` is unsigned (`CHAR_MIN` is 0). rustc's ARM `c_char` is already `u8`,
// so `c_char` needs no override here.

pub type wchar_t = u32;
/// BB10 `time_t` is `_Uint32t`.
pub type time_t = u32;

// `pthread_t` and `pthread_key_t` are 32-bit `int` on BB10 ARM. `nto/mod.rs` already
// defines both as `c_int`. errno is read through `__get_errno_ptr`, as on every nto.

s! {
    pub struct arm_cpu_registers {
        pub gpr: [u32; 16],
        pub spsr: u32,
    }

    /// VFP register file (`ARM_FPU_REGISTERS`). Size 272, align 8.
    #[repr(align(8))]
    pub struct arm_fpu_registers {
        pub reg: [u64; 32],
        pub fpscr: u32,
        pub fpexc: u32,
        pub fpinst: u32,
        pub fpinst2: u32,
    }

    /// `mcontext_t`: `ARM_CPU_REGISTERS` plus `ARM_FPU_REGISTERS`.
    /// `cpu` is 68 bytes; `fpu` starts at offset 72.
    pub struct mcontext_t {
        pub cpu: crate::arm_cpu_registers,
        pub fpu: crate::arm_fpu_registers,
    }

    pub struct stack_t {
        pub ss_sp: *mut c_void,
        pub ss_size: size_t,
        pub ss_flags: c_int,
    }

    /// `jmp_buf` is `struct _jmp_buf[1]`. `__JMPBUFSIZE` is 64, align `double`.
    #[repr(align(8))]
    pub struct jmp_buf {
        pub __savearea: [c_uint; 64],
        pub __flg: c_int,
        pub __msk: [c_long; 2],
    }
}

pub type sigjmp_buf = jmp_buf;
