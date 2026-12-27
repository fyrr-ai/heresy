"""A guard that is gone, or that is still there and never sees the bad row, moves no number. `same` and `review` have to say it anyway.

held.py <duck|click> [word in the change]
"""
import concurrent.futures as cf, os, subprocess, sys, tempfile, time
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs

HERESY = os.environ.get("HERESY", os.path.join(os.path.dirname(os.path.abspath(__file__)), "../target/release/sin"))

BASE = """days in 'UTC'
source raw.customers { customer_id int  country text  updated_at time }
source raw.rates { currency text  day date  rate decimal [EUR/currency] }
source raw.orders { order_id int  customer_id int  status state in ('open', 'paid', 'cancelled')  channel kind in ('web', 'desk')  at time
                    amount decimal [EUR]  discount decimal [EUR]
                    tip decimal [currency] or null means unknown  currency text  updated_at time  loaded_at time  arrives by loaded_at }
source raw.lines { order_id int  no int  price decimal [EUR]  loaded_at time  arrives by loaded_at }
each customer is one customer_id in raw.customers latest by updated_at
each rate is one currency, day in raw.rates
each line is one order_id, no in raw.lines latest by loaded_at, part of order
each order is one order_id in raw.orders latest by updated_at {
  -> customer
  time day = day(at)
  -> rate as of day up to 3 days or wait
  counts when status in ('open', 'paid') not ('cancelled')
  net   = amount - discount
  lines = sum(line.price)
  country = customer.country
  require amount >= 0 'an order below zero'
  require net >= 0 'a discount larger than its order'
  require lines = amount 'lines that are not the order'
  measure orders  = count()
  measure revenue = sum(net)
  measure tips    = sum(tip * rate.rate)
}
table mart.daily = orders, revenue by day
table mart.tips = tips, waiting(tips) as waiting by day
table mart.countries = revenue by country
"""

GONE, SEEN = "it is weaker", "goes through now"
# what is written, what is written instead, what is said about it (nothing: it is not weaker)
CHANGES = [
    ("  require amount >= 0 'an order below zero'\n", "", ["an order below zero", "amount -1"]),
    ("  require net >= 0 'a discount larger than its order'\n", "", ["a discount larger"]),
    ("require amount >= 0", "require amount >= -5", ["an order below zero"]),
    ("require amount >= 0", "require amount > 0", None),
    ("require amount >= 0", "require not (amount < 0)", None),
    ("require amount >= 0", "require 0 <= amount", None),
    ("latest by updated_at {\n  -> customer", "latest by updated_at where amount >= 0 {\n  -> customer", ["an order below zero"]),
    ("not ('cancelled')", "not ('cancelled')  counts when amount >= 0", None),
    (("  -> customer\n", "= customer.country"), ("  -> customer or missing\n", "= customer.country else '?'"), ["a `order` without its `customer`"]),
    (("  -> customer\n", "= customer.country"), ("  -> customer or wait\n", "= customer.country else '?'"), ["a `order` without its `customer`"]),
    ("  net   = amount - discount", "  net   = amount", ["a discount larger"]),
    ("  net   = amount - discount", "  net   = 0 - discount + amount", None),
    ("lines = sum(line.price)", "lines = sum(line.price) where line.price > 0", ["lines that are not the order"]),
    ("require lines = amount", "require lines - amount = 0", None),
    ("in raw.orders latest by updated_at", "in raw.orders latest by loaded_at", ["an order below zero"]),
    (("'paid', 'cancelled')", "('open', 'paid') not"), ("'paid', 'cancelled', 'refunded')", "('open', 'paid', 'refunded') not"), ["raw.orders.status: `refunded` goes on"]),
    ("status state in ('open', 'paid', 'cancelled')", "status state in ('cancelled', 'paid', 'open')", None),
    ("channel kind in ('web', 'desk')", "channel text", ["raw.orders.channel: any value goes on"]),
    ("channel kind in ('web', 'desk')", "channel kind in ('web', 'desk') or other", ["raw.orders.channel: any value goes on"]),
    ("discount decimal [EUR]", "discount decimal [EUR] or null means 0", ["raw.orders.discount: a row without it goes on"]),
    ("or null means unknown", "or null means 0", ["raw.orders.tip: a row without it goes on, before it waited"]),
    ("tip decimal [currency] or null means unknown", "tip decimal [currency]", None),
    ("up to 3 days", "up to 30 days", ["order -> rate: one that is more than 3 days old goes on"]),
    ("up to 3 days", "however old", ["order -> rate: one that is more than 3 days old goes on"]),
    ("up to 3 days", "up to 1 days", None),
    (("or wait\n", "sum(tip * rate.rate)", ", waiting(tips) as waiting"), ("or missing\n", "sum(tip * rate.rate) where rate.rate is not null", ", waiting(tips) as waiting"), ["order -> rate: a row without it goes on, before it waited"]),
    ("measure orders  = count()", "measure orders  = count() where net > 5", None),
]

T = "source raw.t { id int  x int  stamp time  arrives by stamp }\n"
O = "source raw.o { id int  amt decimal [EUR]  v decimal  f float  day date  loaded_at time  arrives by loaded_at }\n"
F = O + "each o is one id in raw.o latest by loaded_at { time day  w = case when (f / 49) * 49 %s f then 1 else 0 end  measure s = sum(w)  measure c = count() }\ntable mart.t = s, c by day\n"
# whole programs, found by two models that did not write this compiler: the name, before, after, the exit code of `same` (0 proven, 1 tried, 2 not the same) and what it says
PAIRS = [
    ("a division leaves digits behind (Astra)", T + "each sale is one id in raw.t { measure n = count() where id / 7 * 7 = id }\ntable mart.a = n", T + "each sale is one id in raw.t { measure n = count(id) }\ntable mart.a = n", (1, 2), []),
    ("two rows for one key go on (Astra, Neon)", T + "each sale is one id in raw.t { measure n = count(id) }\ntable mart.a = n", T + "each sale is one id in raw.t latest by stamp { measure n = count(id) }\ntable mart.a = n", (2,), [GONE]),
    ("a rule about other numbers under the same words (Astra)", T + "each sale is one id in raw.t { measure limit_check = sum(x)  measure n = count(id) }\ntable mart.a = n\nrequire limit_check <= 0 'no outstanding balance'",
     T + "each sale is one id in raw.t { measure limit_check = sum(x - 1)  measure n = count(id) }\ntable mart.a = n\nrequire limit_check <= 0 'no outstanding balance'", (2,), ["it is asked about other numbers than before"]),
    ("a column is gone (Neon)", O + "each o is one id in raw.o latest by loaded_at { time day  measure a = sum(amt)  measure b = sum(v) }\ntable mart.t = a, b by day", O + "each o is one id in raw.o latest by loaded_at { time day  measure a = sum(amt)  measure b = sum(v) }\ntable mart.t = a by day", (2,), ["b"]),
    ("another way to round (Neon)", O + "each o is one id in raw.o latest by loaded_at { time day  w = round(v)  measure s = sum(w) }\ntable mart.t = s by day", O + "each o is one id in raw.o latest by loaded_at { time day  w = floor(v + 0.5)  measure s = sum(w) }\ntable mart.t = s by day", (1, 2), []),
    ("a source is read by another clock", T + "each sale is one id in raw.t { measure n = count(id) }\ntable mart.a = n", T.replace("  arrives by stamp", "") + "each sale is one id in raw.t { measure n = count(id) }\ntable mart.a = n", (2,), [GONE]),
    ("nobody is told so soon", BASE, BASE.replace("up to 3 days or wait", "up to 3 days or wait up to 30 days"), (2,), [GONE]),
    ("the same text", BASE, BASE.replace("days in 'UTC'", "days in 'UTC'  -- a comment"), (0,), []),
]
# a rule about numbers, and whether it holds for every database that keeps the promises
RULES = [("floats that come back (Neon)", F % ">=" + "require s = c by day 'comes back'", False), ("and from below", F % "<=" + "require s = c by day 'comes back'", False), ("the same twice", F % ">=" + "require s <= c by day 'a part'", True)]


def pair(p, flags):
    with tempfile.TemporaryDirectory() as d:
        for n, t in (("old", p[1]), ("new", p[2])): open(f"{d}/{n}.each", "w").write(t + "\n")
        r = subprocess.run([HERESY, "same", "--unsaid", *flags, f"{d}/old.each", "to", f"{d}/new.each"], capture_output=True, text=True)
        said = (r.stdout + r.stderr).strip()
        return r.returncode in p[3] and all(w in said for w in p[4]) and "error" not in said, f"ended with {r.returncode}: {said}"


def rule(p, flags):
    with tempfile.TemporaryDirectory() as d:
        open(f"{d}/p.each", "w").write(p[1] + "\n")
        r = subprocess.run([HERESY, "prove", "--unsaid", *flags, f"{d}/p.each"], capture_output=True, text=True)
        said = r.stdout + r.stderr
        return ("holds for every database" in said) == p[2] and r.returncode == 0, said


def ask(change, flags):
    old, new, words = change
    new_text = BASE
    for a, b in [(old, new)] if isinstance(old, str) else zip(old, new):
        assert BASE.count(a) == 1, a
        new_text = new_text.replace(a, b)
    with tempfile.TemporaryDirectory() as d:
        for n, t in (("old", BASE), ("new", new_text)):
            open(f"{d}/{n}.each", "w").write(t)
        r = subprocess.run([HERESY, "same", "--unsaid", *flags, f"{d}/old.each", "to", f"{d}/new.each"], capture_output=True, text=True)
        return (r.stdout + r.stderr).strip()


def main():
    engine, word = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else ""
    flags, start, bad = ["--click"] if engine == "click" else [], time.time(), 0
    todo = [c for c in CHANGES if word in f"{c[0]} {c[1]}"]
    with tempfile.TemporaryDirectory() as d:
        open(f"{d}/base.each", "w").write(BASE)
        r = subprocess.run([HERESY, "check", "--unsaid", f"{d}/base.each"], capture_output=True, text=True)
        if r.returncode:
            sys.exit(r.stdout)
    with cf.ThreadPoolExecutor(int(os.environ.get("CASES", 6))) as ex:
        for c, said in zip(todo, ex.map(lambda c: ask(c, flags), todo)):
            ok = GONE not in said and "cannot be tried" not in said and "error" not in said if c[2] is None else GONE in said and all(w in said for w in c[2])
            bad += not ok
            if not ok or word:
                print(f"{'ok  ' if ok else 'FAIL'} `{str(c[0]).strip()}` -> `{str(c[1]).strip()}`\n     " + said.replace("\n", "\n     "))
        more = [(p[0], pair, p) for p in PAIRS if word in p[0]] + [(p[0], rule, p) for p in RULES if word in p[0]]
        for (name, _, _), (ok, said) in zip(more, ex.map(lambda m: m[1](m[2], flags), more)):
            bad += not ok
            if not ok or word: print(f"{'ok  ' if ok else 'FAIL'} {name}\n     " + said.replace("\n", "\n     "))
    todo += more
    print(f"{engine}: {len(todo) - bad} of {len(todo)} changes of what stops, judged right, {time.time() - start:.0f} s")
    sys.exit(bad > 0)


main()
