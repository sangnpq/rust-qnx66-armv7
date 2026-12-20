"""Write probe.c and a Rust probe crate for the items in items.py into OUTDIR.

Usage: gen.py OUTDIR [NAME ...]
Each NAME is a constant the Rust libc does not define; it is emitted as MISSING.
"""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from items import ITEMS

RUST_MISSING = set(sys.argv[2:])

MISSING = -999999
HEADERS = """limits.h stddef.h fcntl.h unistd.h errno.h signal.h poll.h pthread.h time.h netdb.h
sys/types.h sys/stat.h sys/wait.h sys/socket.h sys/uio.h sys/un.h sys/time.h sys/utsname.h
netinet/in.h netinet/tcp.h""".split()

out = sys.argv[1]
os.makedirs(os.path.join(out, "rs", "src"), exist_ok=True)

c = [f"#include <{h}>" for h in HEADERS]
for name, cexpr, _ in ITEMS:
    if name == cexpr:
        c.append(f"#ifdef {name}\nconst long v_{name} = (long)({name});\n#else\n"
                 f"const long v_{name} = {MISSING};\n#endif")
    else:
        c.append(f"const long v_{name} = (long)({cexpr});")
open(os.path.join(out, "probe.c"), "w").write("\n".join(c) + "\n")

r = ["#![no_std]", "#![allow(non_upper_case_globals)]", "extern crate libc;",
     "use core::mem::{align_of, offset_of, size_of};"]
for name, _, rexpr in ITEMS:
    expr = str(MISSING) if name in RUST_MISSING else rexpr
    r.append(f"#[no_mangle] #[used] pub static v_{name}: i32 = ({expr}) as i32;")
open(os.path.join(out, "rs", "src", "lib.rs"), "w").write("\n".join(r) + "\n")

open(os.path.join(out, "rs", "Cargo.toml"), "w").write("""[package]
name = "layoutprobe"
version = "0.1.0"
edition = "2021"
publish = false

[lib]
crate-type = ["rlib"]

[dependencies]
libc = "0.2"

[workspace]
""")
