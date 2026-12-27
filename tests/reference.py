"""Every program in docs/reference.md: a block passes the check, a block `refused RULE` is refused with this rule.

base: the shop of the reference; `in THING`: lines inside of `each THING`; `with`: added to the base; `alone`: only what is there
"""
import os, pathlib, re, subprocess, sys, tempfile
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs
from concurrent.futures import ThreadPoolExecutor

HERE = pathlib.Path(__file__).resolve().parent.parent
HERESY = os.environ.get("HERESY", str(HERE / "target/release/sin"))
blocks = re.findall(r"^```sql( refused)?([^\n]*)\n(.*?)^```$", (HERE / "docs/reference.md").read_text(), re.S | re.M)
base = next(b[2] for b in blocks if b[1].strip() == "base")


def program(where, text):
    if where == "alone": return text
    if where == "base": return base
    if where.startswith("in "):
        whole, n = re.subn(rf"(^each {where[3:]} is .*?)(^\}})", lambda m: m[1] + text + m[2], base, flags=re.S | re.M)
        assert n == 1, where
        return whole
    return base + text


def one(b):
    kind, info, text = b
    rule, where = (None, info.strip()) if not kind else (info.split()[0], " ".join(info.split()[1:]) or "with")
    with tempfile.NamedTemporaryFile("w", suffix=".each", delete=False) as f: f.write(program(where, text))
    said = [subprocess.run([HERESY, c, f.name], capture_output=True, text=True) for c in ("check", "test")]
    os.unlink(f.name)
    r = said[0]
    if rule is None: return None if r.returncode == 0 and ("example" not in text or said[1].returncode == 0) else f"should pass:\n{text}{r.stdout}{said[1].stdout}"
    return None if r.returncode and f"[{rule}]" in r.stdout else f"should be refused with [{rule}]:\n{text}{r.stdout}"


with ThreadPoolExecutor(8) as pool: bad = [b for b in pool.map(one, blocks) if b]
print("\n\n".join(bad))
print(f"{len(blocks) - len(bad)} of {len(blocks)} blocks of the reference are as described"); sys.exit(bool(bad))
