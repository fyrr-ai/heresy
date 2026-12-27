"""Random histories: after every load the refresh must equal a build from nothing.

history.py <duck|click> <first seed> <seeds> <steps> files...
"""
import os, random, re, subprocess, sys, time, shutil, datetime as dt
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LANG = os.environ.get("HERESY", HERE + "/target/release/sin")
DUCK, CLICK = os.environ["DUCKDB"], os.environ["CLICKHOUSE"]
WORK = os.environ.get("WORK", HERE + "/target/history")
engine, first, seeds, steps, files = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]), sys.argv[5:]
MERGING = bool(os.environ.get("MERGING"))  # ClickHouse: sources that merge
whole = []
DAY0 = dt.datetime(2026, 10, 20)


def sql(db, text):
    if engine == "duck":
        r = subprocess.run([DUCK, "-no-agent", "-bail", db], input=text, capture_output=True, text=True)
    else:
        r = subprocess.run([CLICK, "local", "--multiquery", "--path", db], input=text, capture_output=True, text=True)
    if r.returncode or "Error" in r.stderr:
        raise SystemExit("load failed: " + r.stderr[:800])


def values(rows):
    def one(v):
        if v is None: return "NULL"
        if isinstance(v, (dt.datetime, dt.date)): return f"'{v}'"
        return repr(v) if not isinstance(v, str) else f"'{v}'"
    return ", ".join("(" + ", ".join(one(v) for v in r) + ")" for r in rows)


class World:
    """A small shop where everything collides: few customers, days, currencies and products."""

    def __init__(self, seed):
        self.r = random.Random(seed)
        self.now = DAY0
        self.orders, self.next = {}, 1
        self.n = 0

    def step(self):
        r, out = self.r, {t: [] for t in ("orders", "order_lines", "rates", "customers", "products", "stock", "subscription_events")}
        self.now += dt.timedelta(hours=r.choice([1, 7, 24, 24, 30]))
        now = self.now
        self.n += 1
        moment = lambda back: now - dt.timedelta(seconds=r.randrange(0, back * 86400)) if r.random() < .8 else (now - dt.timedelta(days=r.randrange(back))).replace(hour=0, minute=0, second=0)
        for _ in range(r.choice([0, 1, 3, 12]) if self.n > 1 else 40):
            o = self.next
            self.next += 1
            row = [o, r.randrange(1, 9), moment(12), r.choice(["EUR", "USD", "USD", "CZK", "GBP"]), r.choice([0, 1, 2, 10, 99.99]), r.choice(["paid", "shipped", "cancelled"])]
            self.orders[o] = row
            out["orders"].append(row + [now, now])
            for n in range(1, r.choice([1, 2, 2, 4])):
                out["order_lines"].append([o, n, r.randrange(1, 6), r.choice([1, 2, 5]), r.choice([1, 3.5]), r.choice([0, 1, 2.25]), now])
        for _ in range(r.choice([0, 1, 4])):  # an old order changes, also its day, customer or currency
            if self.orders:
                o = r.choice(list(self.orders))
                row = self.orders[o]
                i = r.choice([1, 2, 3, 4, 5])
                row[i] = {1: r.randrange(1, 9), 2: moment(12), 3: r.choice(["EUR", "USD", "CZK"]), 4: r.choice([0, 5, 7.5]), 5: r.choice(["paid", "cancelled"])}[i]
                out["orders"].append(row + [now + dt.timedelta(seconds=1), now])
        if r.random() < .3 and self.orders:  # a line that comes after its order
            out["order_lines"].append([r.choice(list(self.orders)), 10 + self.n, r.randrange(1, 6), 1, 1, 1.5, now])
        for _ in range(r.choice([0, 1, 2, 5]) if self.n > 1 else 25):
            out["rates"].append([r.choice(["USD", "CZK", "GBP"]), (now - dt.timedelta(days=r.randrange(12))).date(), r.choice([0.04, 0.9, 1.1, 1.25]), now])
        for _ in range(r.choice([0, 0, 1, 2]) if self.n > 1 else 4):
            out["customers"].append([r.randrange(1, 9), r.choice(["ES", "IT", "PT"]), now, now])
        for _ in range(r.choice([0, 0, 1]) if self.n > 1 else 3):
            out["products"].append([r.randrange(1, 6), r.choice(["shoes", "hats"]), now])
        for _ in range(r.choice([0, 1, 3])):
            out["stock"].append([r.randrange(1, 6), (now - dt.timedelta(days=r.randrange(12))).date(), r.randrange(0, 9), now])
        for _ in range(r.choice([0, 1, 3])):
            out["subscription_events"].append([r.randrange(1, 5), moment(9), r.choice(["start", "pause", "resume", "cancel"]), now])
        # one version per key and load: a tie has no right answer
        for t, k in {"rates": 2, "customers": 1, "products": 1, "stock": 2, "orders": 1, "subscription_events": 2}.items():
            last = {}
            for row in out[t]:
                last[tuple(row[:k])] = row
            out[t] = list(last.values())
        return "".join(f"INSERT INTO raw.{t} VALUES {values(v)};\n" for t, v in out.items() if v) + f"{'DELETE FROM raw.clock WHERE true' if engine == 'duck' else 'TRUNCATE TABLE raw.clock'};\nINSERT INTO raw.clock VALUES ('{now + dt.timedelta(minutes=5)}');\n"


def history(seed):
    db = f"{WORK}/{engine}{seed}"
    shutil.rmtree(db, ignore_errors=True)
    if os.path.exists(db): os.remove(db)
    schema = open(f"{HERE}/tests/seed_{engine}.sql").read().split("insert into")[0]
    if not MERGING: sql(db, schema)
    if MERGING:
        # the tables of a real warehouse: old versions of a row disappear whenever the engine likes
        keys = dict(orders="order_id|updated_at", order_lines="order_id, line_no|loaded_at", rates="currency, day|loaded_at", customers="customer_id|updated_at", products="product_id|loaded_at", stock="product_id, day|loaded_at")
        for t, k in keys.items():
            key, v = k.split("|"); schema = re.sub(rf"(raw\.{t}\(.*?engine = )MergeTree order by tuple\(\)", rf"\1ReplacingMergeTree({v}) order by ({key})", schema)
        sql(db, schema.replace("create database if not exists", "create database if not exists"))
    w, refreshes = World(seed), 0
    flags = ["--db=" + db] + (["--click"] if engine == "click" else [])
    for step in range(steps):
        load = w.step()
        sql(db, load)
        if MERGING and random.Random(seed * 100 + step).random() < 0.6: sql(db, "".join(f"OPTIMIZE TABLE raw.{t} FINAL;" for t in keys))
        for command in ("refresh", "audit"):
            r = subprocess.run([LANG, command, "--accept", "--unsaid", *flags, *files], capture_output=True, text=True)
            if "old rows of a source changed" in r.stdout or "behind the newest" in r.stdout: whole.append((seed, step))
            if r.returncode:
                return f"seed {seed} step {step + 1}: {command} failed\n{r.stdout[-1500:]}{r.stderr[-1500:]}\nlast load:\n{load[:1500]}"
        refreshes += 1
    shutil.rmtree(db, ignore_errors=True)
    if os.path.exists(db): os.remove(db)
    return refreshes


os.makedirs(WORK, exist_ok=True)
t = time.time()
with ThreadPoolExecutor(4) as pool:
    results = list(pool.map(history, range(first, first + seeds)))
bad = [r for r in results if isinstance(r, str)]
print(f"{engine}: {sum(r for r in results if isinstance(r, int))} refreshes equal a full build, {len(bad)} histories failed, {time.time() - t:.0f} s" + (f"; built whole because something slipped in: {len(whole)}" if whole else ""))
if bad:
    print(bad[0])
    sys.exit(1)
