"""What a source can do to us, and honest days that look like it. A fault has to be noticed before anybody reads the numbers; an honest day must pass.

faults.py <duck|click> [word in the name]      TABLE=1 prints a table
"""
import concurrent.futures as cf, os, random, shutil, subprocess, sys, time
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LANG = os.environ.get("HERESY", HERE + "/target/release/sin")
DUCK, CLICK = os.environ["DUCKDB"], os.environ["CLICKHOUSE"]
WORK = os.environ.get("WORK", HERE + "/target/faults")
engine, word = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else ""

PROGRAM = """days in 'UTC'
source raw.rates     { currency text  day date  eur_per_unit decimal [EUR/currency]  loaded_at time  arrives by loaded_at }
source raw.customers { customer_id int  country text  updated_at time  loaded_at time  arrives by loaded_at }
source raw.kinds     { kind text  title text }
source raw.orders    { order_id int  customer_id int  kind text  ordered_at time  currency text  amount decimal [currency]  discount decimal [currency] or null means 0
                       status state in ('paid', 'shipped', 'cancelled')  updated_at time  loaded_at time  arrives by loaded_at }
each rate     is one currency, day in raw.rates latest by loaded_at
each customer is one customer_id in raw.customers latest by updated_at
each kind     is one kind in raw.kinds
each order is one order_id in raw.orders latest by updated_at {
  -> customer or missing
  -> kind or missing
  -> rate or wait
  time day = day(ordered_at)
  country = customer.country else 'unknown'
  title   = kind.title else 'unknown'
  net     = (amount - discount) * rate.eur_per_unit
  counts when status in ('paid', 'shipped') not ('cancelled')
  require amount >= 0 'an order never costs less than nothing'
  measure orders  = count()
  measure revenue = sum(net)
}
table mart.daily = orders, revenue, waiting(revenue) as waiting by day, country
table mart.kinds = orders by title
"""
DAYS, PER_DAY, CUSTOMERS = 35, 300, 400          # history: 1 November until 5 December; the new day is 6 December
D = lambda n: time.strftime("%Y-%m-%d", time.gmtime(1793491200 + 86400 * n))          # 2026-11-01


class World:
    """All rows of a shop until a day, as tuples; a case changes what the new day brings."""

    def __init__(self, seed=1):
        self.r = random.Random(seed)
        self.rates, self.customers, self.orders, self.kinds, self.after = [], [], [], [("book", "Books"), ("toy", "Toys"), ("tea", "Tea")], []
        self.usd = 0.92
        self.next = 1

    def day_rates(self, n):
        self.usd *= 1 + self.r.uniform(-0.006, 0.006)
        return [("EUR", D(n), "1", f"{D(n)} 00:10:00"), ("USD", D(n), f"{self.usd:.6f}", f"{D(n)} 00:10:00"), ("CZK", D(n), f"{0.04 * (1 + self.r.uniform(-.004, .004)):.6f}", f"{D(n)} 00:10:00")]

    def day_customers(self, n, count, first):
        return [(first + i, self.r.choice(["CZ", "DE", "AT", "PL"]), f"{D(n)} 08:00:00", f"{D(n)} 23:30:00") for i in range(count)]

    def day_orders(self, n, count, voucher=0.3):
        out = []
        for i in range(count):
            minute = self.r.randrange(24 * 60)
            at = f"{D(n)} {minute // 60:02}:{minute % 60:02}:{self.r.randrange(60):02}"
            amount = round(self.r.lognormvariate(3.5, 0.6), 2)
            status = self.r.choices(["paid", "shipped", "cancelled"], [60, 32, 8])[0]
            out.append(dict(order_id=self.next, customer_id=self.r.randrange(1, CUSTOMERS), kind=self.r.choices(["book", "toy", "tea"], [5, 3, 2])[0], ordered_at=at, currency=self.r.choices(["EUR", "USD", "CZK"], [5, 2, 3])[0],
                            amount=amount, discount=round(amount * .1, 2) if self.r.random() < voucher else None, status=status, updated_at=at, loaded_at=f"{D(n + 1)} 01:00:00"))
            self.next += 1
        return out


def rows(table, all_):
    text = lambda v: "NULL" if v is None else f"'{v}'" if isinstance(v, str) else str(v)
    tuples = [tuple(o.values()) if isinstance(o, dict) else o for o in all_]
    return "".join(f"INSERT INTO {table} VALUES " + ", ".join("(" + ", ".join(map(text, t)) + ")" for t in tuples[i:i + 2000]) + ";\n" for i in range(0, len(tuples), 2000))


def later(o, **new):
    return {**o, **new}


NEW = DAYS                                         # the number of the new day
AT = f"{D(NEW + 1)} 01:00:00"


# each case changes the new day: w.orders, w.rates, w.customers hold what is new; w.after is SQL that runs last
def nothing(w): pass
def discount_empty(w): w.orders = [later(o, discount=None) for o in w.orders]
def twice(w): w.orders += [later(o, order_id=o["order_id"] + 500000) for o in w.orders]
def some_twice(w): w.orders += [later(o, order_id=o["order_id"] + 500000) for o in w.orders[:120]]
def few_twice(w): w.orders += [later(o, order_id=o["order_id"] + 500000) for o in w.orders[:40]]
def state(w): w.orders[3]["status"] = "refunded"
def cents(w): w.orders = [later(o, amount=round(o["amount"] * 100), discount=o["discount"] and round(o["discount"] * 100)) for o in w.orders]
def already_eur(w): w.orders = [later(o, amount=round(o["amount"] * .9, 2)) if o["currency"] == "USD" else o for o in w.orders]
def no_customers(w): w.after.append("DELETE FROM raw.customers;")
def fewer_customers(w): w.after.append("DELETE FROM raw.customers WHERE customer_id % 3 = 0;")
def no_kinds(w): w.after.append("DELETE FROM raw.kinds;")
def half(w): w.orders = [o for o in w.orders if o["ordered_at"][11:13] < "12"]
def no_rates(w): w.rates = []
def zone(w): w.orders = [later(o, ordered_at=time.strftime("%Y-%m-%d %H:%M:%S", time.gmtime(time.mktime(time.strptime(o["ordered_at"], "%Y-%m-%d %H:%M:%S")) - time.timezone + 7200))) for o in w.orders]
def negative(w): w.orders[3]["amount"] = -50
def zero(w): w.orders = [later(o, amount=0, discount=None) for o in w.orders]
def lost_ids(w): w.orders = [later(o, customer_id=0) for o in w.orders]
def half_ids(w): w.orders = [later(o, customer_id=0) if i % 2 else o for i, o in enumerate(w.orders)]
def inverted(w): w.rates = [(c, d, f"{1 / float(r):.6f}", a) for c, d, r, a in w.rates]
def spelled(w): w.orders = [later(o, status=o["status"].upper()) for o in w.orders]
def one_currency(w): w.orders = [later(o, currency="EUR") for o in w.orders]
def in_place(w): w.after.append("UPDATE raw.orders SET amount = 9000 WHERE order_id = 9005;")
def silent(w): w.orders, w.rates, w.customers = [], [], []
def nan_rate(w): pass


# honest days
def sale(w): w.orders = [later(o, amount=round(o["amount"] * .8, 2), discount=round(o["amount"] * .16, 2) if i % 5 else None) for i, o in enumerate(w.orders)]
def holiday(w): w.orders = w.orders[:200]
def shut(w): w.orders = w.orders[:40]
def rise(w): w.orders = [later(o, amount=round(o["amount"] * 1.6, 2)) for o in w.orders]
def new_kind(w):
    w.after.append("INSERT INTO raw.kinds VALUES ('game', 'Games');")
    w.orders = [later(o, kind="game") if i % 10 < 6 else o for i, o in enumerate(w.orders)]
def big_customer(w): w.orders = [later(o, customer_id=77) if i % 10 < 6 else o for i, o in enumerate(w.orders)]
def import_(w): w.orders += [later(o, loaded_at=AT) for n in range(-30, -10) for o in w.day_orders(n, 300)]
def again(w): w.orders += [later(o, loaded_at=AT) for o in w.sent[-300:]]
def shipped(w): w.orders += [later(o, loaded_at=AT, status="shipped", updated_at=f"{D(NEW)} 20:00:00") for o in w.sent[-250:] if o["status"] == "paid"]
def devalued(w): w.rates = [(c, d, f"{float(r) * (.95 if c == 'CZK' else 1):.6f}", a) for c, d, r, a in w.rates]
def reload_(w): w.after.append(f"UPDATE raw.customers SET loaded_at = '{D(NEW)} 23:45:00';")
def few_left(w): w.after.append("DELETE FROM raw.customers WHERE customer_id = 7;")
def small(w): w.orders = w.orders[:8]


STOP, TELL = "stopped", "note"
# name, what the new day is like, what the run must say (a word), and whether it stops, tells or passes; None in place of the word: nobody can see it here, said openly
FAULTS = [
    ("a column that is often empty is empty everywhere", discount_empty, TELL, "raw.orders.discount is empty"),
    ("the same orders again under new numbers", twice, STOP, "come twice"),
    ("a part of them again under new numbers", some_twice, STOP, "come twice"),
    ("a state that nobody described", state, STOP, "nobody has described"),
    ("amounts in cents", cents, STOP, "did its unit change"),
    ("all customers are gone", no_customers, STOP, "raw.customers is empty"),
    ("a third of the customers is gone", fewer_customers, STOP, "has lost"),
    ("a table without arrivals is empty", no_kinds, STOP, "raw.kinds is empty"),
    ("half of the day is missing", half, TELL, "fewer new rows"),
    ("no rates for the day", no_rates, TELL, "nothing has arrived"),
    ("a local time sent as UTC", zone, STOP, "later than the row arrived"),
    ("one amount below zero", negative, STOP, "less than nothing"),
    ("amounts of 0", zero, STOP, "amount is empty or 0"),
    ("the customers' numbers are lost", lost_ids, STOP, "customer_id is empty or 0"),
    ("half of the customers' numbers are lost", half_ids, STOP, "customer_id is empty or 0"),
    ("a rate the wrong way round", inverted, STOP, "larger step than ever"),
    ("states in another spelling", spelled, STOP, "nobody has described"),
    ("all in one currency", one_currency, STOP, "currency is the same in all new rows"),
    ("an old order changed in place", in_place, TELL, "say something else now"),
    ("nothing arrives at all", silent, TELL, "nothing has arrived"),
    ("dollars that are euros already", already_eur, None, ""),
    ("one order in eight again under a new number", few_twice, None, ""),
]
HONEST = [("a plain day", nothing), ("a sale", sale), ("a holiday", holiday), ("prices rise by 60 %", rise), ("a new kind sells best", new_kind), ("one customer orders most", big_customer),
          ("6,000 old orders are imported", import_), ("the last day is sent again", again), ("yesterday's orders are shipped", shipped), ("a currency loses 5 %", devalued), ("the customers are loaded anew", reload_),
          ("one customer is deleted", few_left), ("eight orders", small), ("a day almost without orders", shut)]
MAY_TELL = {"6,000 old orders are imported", "a day almost without orders", "eight orders", "one customer is deleted", "the customers are loaded anew", "a holiday"}


def run_sql(db, text):
    cmd = [DUCK, "-no-agent", "-bail", db] if engine == "duck" else [CLICK, "local", "--multiquery", "--path", db]
    r = subprocess.run(cmd, input=text, capture_output=True, text=True)
    if r.returncode or "Error" in r.stderr: raise SystemExit(f"{db}: {r.stderr[:600]}")
    return r.stdout


TABLES = {"rates": "currency S, day D, eur_per_unit M6, loaded_at T", "customers": "customer_id I, country S, updated_at T, loaded_at T", "kinds": "kind S, title S",
          "orders": "order_id I, customer_id I, kind S, ordered_at T, currency S, amount M2, discount N2, status S, updated_at T, loaded_at T"}
TYPES = {"duck": {"S": "VARCHAR", "D": "DATE", "I": "INTEGER", "T": "TIMESTAMP", "M6": "DECIMAL(18,6)", "M2": "DECIMAL(18,2)", "N2": "DECIMAL(18,2)"},
         "click": {"S": "String", "D": "Date", "I": "Int64", "T": "DateTime64(3, 'UTC')", "M6": "Decimal(18, 6)", "M2": "Decimal(18, 2)", "N2": "Nullable(Decimal(18, 2))"}}


def create():
    out = "CREATE SCHEMA raw;\n" if engine == "duck" else "CREATE DATABASE raw;\n"
    for t, cols in TABLES.items():
        cols = ", ".join(f"{c.split()[0]} {TYPES[engine][c.split()[1]]}" for c in cols.split(", "))
        out += f"CREATE TABLE raw.{t} ({cols})" + ("" if engine == "duck" else " ENGINE = MergeTree ORDER BY tuple()") + ";\n"
    return out


def refresh(db, day):
    flags = ["--click"] if engine == "click" else []
    r = subprocess.run([LANG, "refresh", "--unsaid", *flags, f"--db={db}", f"--now={D(day + 1)}T01:30", f"{WORK}/{engine}/p.each"], capture_output=True, text=True)
    return r.returncode, r.stdout + r.stderr


def base():
    os.makedirs(f"{WORK}/{engine}", exist_ok=True)
    open(f"{WORK}/{engine}/p.each", "w").write(PROGRAM)
    w, db = World(), f"{WORK}/{engine}/base"
    shutil.rmtree(db, ignore_errors=True)
    if os.path.exists(db): os.remove(db)
    w.rates = [r for n in range(DAYS) for r in w.day_rates(n)]
    w.customers = w.day_customers(-30, CUSTOMERS, 1)
    w.orders = [o for n in range(DAYS) for o in w.day_orders(n, w.r.randrange(PER_DAY - 30, PER_DAY + 30))]
    # two loads as a run each: the history as a whole, then an ordinary day
    old = [o for o in w.orders if o["loaded_at"] <= f"{D(DAYS - 1)} 02:00:00"]
    run_sql(db, create() + rows("raw.rates", w.rates[:-3]) + rows("raw.customers", w.customers) + rows("raw.kinds", w.kinds) + rows("raw.orders", old))
    for n, more in ((DAYS - 2, ""), (DAYS - 1, rows("raw.rates", w.rates[-3:]) + rows("raw.orders", w.orders[len(old):]))):
        if more: run_sql(db, more)
        code, said = refresh(db, n)
        if code or "note" in said: raise SystemExit(f"the base does not build in silence:\n{said[-1500:]}")
    w.sent, w.orders, w.rates, w.customers = w.orders, [], [], []
    return db, w


def copied(old, new):
    subprocess.run(["cp", "-a", old, new], check=True)
    # the engine keeps the place of its folders in links
    for folder, dirs, files in os.walk(new):
        for f in dirs + files:
            link = os.path.join(folder, f)
            if os.path.islink(link) and os.readlink(link).startswith(old + "/"):
                to = os.readlink(link).replace(old, new, 1)
                os.remove(link); os.symlink(to, link)


def case(name, change, world):
    import copy
    w, db = copy.deepcopy(world), f"{WORK}/{engine}/{name.replace(' ', '_').replace(chr(39), '').replace('%', '')}"
    shutil.rmtree(db, ignore_errors=True)
    if os.path.exists(db): os.remove(db)
    copied(f"{WORK}/{engine}/base", db)
    w.orders, w.rates, w.customers = w.day_orders(NEW, PER_DAY), w.day_rates(NEW), w.day_customers(NEW, 5, CUSTOMERS + 1)
    change(w)
    after = "".join(w.after)
    if engine == "click":
        import re
        after = re.sub(r"UPDATE (\S+) SET ([^;]*?)( WHERE [^;]*)?;", lambda m: f"ALTER TABLE {m[1]} UPDATE {m[2]}{m[3] or ' WHERE true'} SETTINGS mutations_sync = 1;", after)
        after = re.sub(r"DELETE FROM (\S+?)( WHERE [^;]*)?;", lambda m: f"ALTER TABLE {m[1]} DELETE{m[2] or ' WHERE true'} SETTINGS mutations_sync = 1;", after)
    run_sql(db, rows("raw.rates", w.rates) + rows("raw.customers", w.customers) + rows("raw.orders", w.orders) + after)
    code, said = refresh(db, NEW)
    lines = [l for l in said.splitlines() if l.startswith((STOP, TELL)) and "more had nothing new" not in l]
    shown = [l for l in said.splitlines() if l.startswith((STOP, TELL, "    ", "error"))]
    if engine == "duck": os.remove(db)
    else: shutil.rmtree(db)
    return code, lines, shown, said


def main():
    start = time.time()
    db, world = base()
    todo = [(*f, True) for f in FAULTS if word in f[0]] + [(n, c, None, "", False) for n, c in HONEST if word in n]
    bad, blind = 0, 0
    with cf.ThreadPoolExecutor(int(os.environ.get("CASES", 6))) as ex:
        for (name, _, want, words, fault), (code, lines, shown, said) in zip(todo, ex.map(lambda t: case(t[0], t[1], world), todo)):
            if fault and want is None: ok, what = not lines, "nobody can see it"
            elif fault: ok, what = any(l.startswith(want) and words in l for l in lines) and (code != 0) == (want == STOP), lines[0] if lines else "silence"
            else: ok, what = code == 0 and (not lines or name in MAY_TELL), lines[0] if lines else "passes"
            bad += not ok
            blind += fault and want is None
            if os.environ.get("TABLE"): print(f"| {name} | {what} |")
            elif not ok or word: print(f"{'ok  ' if ok else 'FAIL'} {name}: wanted {want} `{words}`" + "".join(f"\n       {l}" for l in (shown if ok else said.splitlines()[-14:])))
    f = [t for t in todo if t[4]]
    print(f"{engine}: {len(todo) - bad} of {len(todo)} as expected ({len(f)} faults, {blind} of them out of reach, {len(todo) - len(f)} honest days), {time.time() - start:.0f} s")
    sys.exit(bad > 0)


main()
