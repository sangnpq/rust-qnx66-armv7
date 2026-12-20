"""Compare C (probe.s) and Rust (rust.s) values. Exit 1 on any difference."""
import os, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from items import ITEMS
from parse import parse

MISSING = -999999

def sgn(x):
    x &= 0xffffffff
    return x - (1 << 32) if x >> 31 else x

def show(v):
    return "MISSING" if v == MISSING else str(v)

c, r = parse(sys.argv[1]), parse(sys.argv[2])
diffs = 0
for name, _, _ in ITEMS:
    if name not in c or name not in r:
        print(f"NOPARSE {name}: C={name in c} Rust={name in r}")
        diffs += 1
        continue
    cv, rv = sgn(c[name]), sgn(r[name])
    if cv != rv:
        print(f"DIFF {name}: C={show(cv)} Rust={show(rv)}")
        diffs += 1
absent = [n for n, _, _ in ITEMS if sgn(c.get(n, 0)) == MISSING and sgn(r.get(n, 0)) == MISSING]
if absent:
    print(f"crosscheck: absent on both sides: {' '.join(absent)}")
print(f"crosscheck: {len(ITEMS)} items, {diffs} differences")
sys.exit(1 if diffs else 0)
