"""Read rustc output on stdin; print constants of items.py that `libc` lacks.

Exit 1 when the build failed for any other reason, so the caller does not hide real errors.
"""
import os, re, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from items import ITEMS

consts = {name for name, cexpr, _ in ITEMS if name == cexpr}
log = sys.stdin.read()
missing = set(re.findall(r"cannot find value `(\w+)` in crate `libc`", log))
errors = re.findall(r"^error(?:\[E\d+\])?: (.*)$", log, re.M)
other = [e for e in errors
         if not re.match(r"cannot find value `\w+` in crate `libc`", e)
         and not e.startswith("could not compile")
         and not re.match(r"aborting due to", e)]
unknown = missing - consts
if other or unknown or (errors and not missing):
    sys.stderr.write(log)
    sys.exit(1)
print(" ".join(sorted(missing)))
