"""How much does `sin same` see? Every small change of a program must be found on tiny databases, or the verdict
"tried, not proven" would be worth nothing. python3 tests/same.py duck|click [word]

An idea of the second attack: two outside models showed changes that `same` and `review` had missed."""
import concurrent.futures as cf, os, subprocess, sys, tempfile, time
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs

HERE = os.path.dirname(os.path.abspath(__file__))
HERESY = os.environ.get("HERESY", f"{HERE}/../target/release/sin")

BASE = """
days in 'Europe/Prague'

source raw.rates { currency text  day date  per_unit decimal [EUR/currency]  loaded_at time  arrives by loaded_at }
source raw.customers { customer_id int  country text or null  segment text or ''  since_day date  updated_at time  loaded_at time  arrives by loaded_at }
source raw.orders {
  order_id int  customer_id int  currency text  amount decimal [currency]  discount decimal [EUR] or null  items int [piece]
  status text in ('open', 'paid', 'sent', 'cancelled')  code text
  ordered_at time  sent_at time or null  updated_at time  loaded_at time
  arrives by loaded_at
}
source raw.lines { order_id int  line_no int  product text  quantity int [piece]  price decimal [EUR/piece]  loaded_at time  arrives by loaded_at }
source raw.stock { product text  day date  on_hand int [piece] at day  loaded_at time  arrives by loaded_at }

each rate     is one currency, day in raw.rates latest by loaded_at
each customer is one customer_id in raw.customers latest by updated_at
each order is one order_id in raw.orders latest by updated_at {
  -> customer or missing
  -> rate or wait
  time day
  day       = day(ordered_at)
  country   = customer.country else 'unknown'
  segment   = customer.segment else 'none'
  box       = customer.segment else '07'
  money     = amount * rate.per_unit
  net       = money - (discount else 0)
  cents     = round(money, 2)
  first_day = min(day) per customer_id
  place     = row(order_id) per customer_id by ordered_at
  early     = hour(ordered_at) < 6
  slow      = hours(sent_at - ordered_at) > 24
  due       = day + 14
  pieces    = sum(line.quantity)
  big       = pieces >= 3
  counts when status != 'cancelled'
  since 2026-11-01 counts when amount > 1
  measure orders    = count()
  measure buyers    = count(distinct customer_id)
  measure revenue   = sum(money)
  measure net       = sum(net)
  measure rounded   = sum(cents)
  measure cut       = sum(round(discount, 2))
  measure early     = count() where early
  measure slow      = count() where slow
  measure new_ones  = count() where place = 1
  measure young     = count() where day - first_day <= 30
  measure weekdays  = count() where weekday(day) <= 5
  measure coded     = count() where code like 'AB%'
  measure long_code = count() where length(code) > 3
  measure worth     = count() where (net else 0) > 50
  measure big       = count() where big
  measure known     = count() where money is not null
}
each line is one order_id, line_no in raw.lines, part of order {
  value = quantity * price
  share = order.money split by quantity
  measure cost   = sum(value) where order.money is not null
  measure shared = sum(share)
}
each count is one product, day in raw.stock latest by loaded_at {
  time day
  measure units = sum(on_hand) at last day per product
}
measure margin = (revenue - cost) / revenue
"""

# name of the table: its text. Each table is there for the changes that name it.
TABLES = {
    "mart.a": "orders, buyers, new_ones by month, country",
    "mart.b": "net, rounded, complete(revenue) as revenue, waiting(net) as waiting, waiting(rounded) as waiting2 by day",
    "mart.c": "early, slow, young, weekdays, coded, long_code, big by month",
    "mart.d": "worth, orders by month",
    "mart.e": "revenue, waiting(revenue) as waiting by month, country when revenue > 100",
    "mart.f": "orders, rank(orders) per month as place by month, country when place <= 3",
    "mart.g": "orders, trailing(orders, 7) as last_days, previous(orders) as day_before, running(orders) per month as so_far by day",
    "mart.h": "orders by country when orders > 3",
    "mart.i": "units by month",
    "mart.j": "orders by segment",
    "mart.k": "margin, waiting(margin) as waiting by month when margin > 0.2",
    "mart.l": "shared, waiting(shared) as waiting by day, line.product",
    "mart.m": "order_id, due, first_day, pieces of each order where items >= 2",
    "mart.n": "orders, orders / (orders per month) as share by month, country",
    "mart.o": "buyers by month when buyers >= 2",
    "mart.p": "orders, previous(orders, 12) as year_before by month",
    "mart.q": "orders, running(orders) per year as so_far by month",
    "mart.r": "orders by box",
    "mart.t": "cut by day",
    "mart.s": "rounded, waiting(rounded) as waiting by day",
    "mart.u": "early by day",
    "mart.v": "orders by country as one, segment as two",
    "mart.w": "order_id, country as one, segment as two, country as three of each order",
}

# a table, what is written, what is written instead: other numbers
OTHER = [
    ("mart.u", "early by day", "early by day where early"),
    ("mart.v", "country as one, segment as two", "segment as one, country as two"),
    ("mart.w", "country as three", "segment as three"),
    ("mart.w", "status != 'cancelled'", "status != 'open'"),  # which rows are listed
    ("mart.w", "since 2026-11-01 counts when amount > 1", ""),
    ("mart.a", "customer.country else 'unknown'", "customer.country else 'none'"),
    ("mart.a", "count(distinct customer_id)", "count(customer_id)"),
    ("mart.a", "status != 'cancelled'", "status != 'open'"),
    ("mart.a", "status != 'cancelled'", "status in ('paid', 'sent')"),
    ("mart.a", "since 2026-11-01 counts when amount > 1", "since 2026-11-02 counts when amount > 1"),
    ("mart.a", "since 2026-11-01 counts when amount > 1", "since 2026-11-01 counts when amount >= 1"),
    ("mart.a", "since 2026-11-01 counts when amount > 1", ""),
    ("mart.a", "row(order_id) per customer_id by ordered_at", "row(order_id) per customer_id by ordered_at desc"),
    ("mart.a", "raw.orders latest by updated_at", "raw.orders latest by loaded_at"),
    ("mart.a", "raw.customers latest by updated_at", "raw.customers latest by loaded_at"),
    ("mart.a", "'Europe/Prague'", "'UTC'"),
    ("mart.a", "'Europe/Prague'", "'Europe/London'"),
    ("mart.a", "place = 1", "place <= 2"),
    ("mart.a", "-> customer or missing", "-> customer or skip"),
    ("mart.b", "discount else 0", "discount else 1"),
    ("mart.b", "round(money, 2)", "money"),
    ("mart.b", "round(money, 2)", "round(money, 1)"),
    ("mart.b", "money - (discount else 0)", "money + (discount else 0)"),
    ("mart.b", "complete(revenue)", "revenue"),
    ("mart.b", "measure rounded   = sum(cents)", "measure rounded   = avg(cents)"),
    ("mart.b", "amount * rate.per_unit", "amount * rate.per_unit * 1.000001"),
    ("mart.s", "measure rounded   = sum(cents)", "measure rounded   = round(sum(money), 2)"),  # each order rounded, or the bill
    ("mart.t", "sum(round(discount, 2))", "round(sum(discount), 2)"),
    ("mart.t", "sum(round(discount, 2))", "sum(discount)"),
    ("mart.r", "else '07'", "else '7'"),  # texts, not numbers
    ("mart.c", "hour(ordered_at) < 6", "hour(ordered_at) < 7"),
    ("mart.c", "hour(ordered_at) < 6", "hour(ordered_at) <= 6"),
    ("mart.c", "sent_at - ordered_at) > 24", "sent_at - ordered_at) > 25"),
    ("mart.c", "sent_at - ordered_at) > 24", "sent_at - ordered_at) >= 24"),
    ("mart.c", "day - first_day <= 30", "day - first_day <= 31"),
    ("mart.c", "day - first_day <= 30", "day - first_day < 30"),
    ("mart.c", "weekday(day) <= 5", "weekday(day) <= 6"),
    ("mart.c", "weekday(day) <= 5", "weekday(day) < 5"),
    ("mart.c", "code like 'AB%'", "code like 'A%'"),
    ("mart.c", "code like 'AB%'", "code = 'AB'"),
    ("mart.c", "length(code) > 3", "length(code) > 4"),
    ("mart.c", "pieces >= 3", "pieces >= 4"),
    ("mart.c", "pieces >= 3", "pieces > 3"),
    ("mart.c", "sum(line.quantity)", "count(line)"),
    ("mart.d", "net else 0) > 50", "net else 0) > 60"),
    ("mart.d", "net else 0) > 50", "net else 0) >= 50"),
    ("mart.e", "revenue > 100", "revenue > 120"),
    ("mart.e", "revenue > 100", "revenue >= 100"),
    ("mart.e", "revenue > 100", "revenue > 1000"),
    ("mart.f", "place <= 3", "place <= 4"),
    ("mart.f", "place <= 3", "place < 3"),
    ("mart.f", "rank(orders) per month", "rank(orders) per country"),
    ("mart.g", "trailing(orders, 7)", "trailing(orders, 8)"),
    ("mart.g", "trailing(orders, 7)", "trailing(orders, 6)"),
    ("mart.g", "previous(orders)", "previous(orders, 2)"),
    ("mart.g", "running(orders) per month", "running(orders) per quarter"),
    ("mart.h", "orders > 3", "orders > 4"),
    ("mart.h", "orders > 3", "orders >= 3"),
    ("mart.i", "sum(on_hand) at last day per product", "max(on_hand) at last day per product"),
    ("mart.i", "raw.stock latest by loaded_at", "raw.stock where on_hand > 0"),
    ("mart.j", "customer.segment else 'none'", "customer.segment else '-'"),
    ("mart.k", "margin > 0.2", "margin > 0.25"),
    ("mart.k", "margin > 0.2", "margin >= 0.2"),
    ("mart.k", "margin > 0.2", "margin < 0.2"),
    ("mart.k", "(revenue - cost) / revenue", "(revenue - cost) / cost"),
    ("mart.l", "split by quantity", "split by value"),
    ("mart.m", "day + 14", "day + 15"),
    ("mart.m", "min(day) per customer_id", "max(day) per customer_id"),
    ("mart.m", "items >= 2", "items > 2"),
    ("mart.m", "items >= 2", "items >= 3"),
    ("mart.n", "(orders per month)", "(orders per all)"),
    ("mart.o", "buyers >= 2", "buyers >= 3"),
    ("mart.p", "previous(orders, 12)", "previous(orders, 11)"),
    ("mart.q", "running(orders) per year", "running(orders) per quarter"),
]

# written in another way: the same numbers; `words` that must be said as well
SAME = [
    ("mart.a", "status != 'cancelled'", "status in ('open', 'paid', 'sent')"),
    ("mart.a", "count(distinct customer_id)", "count(distinct customer_id) where customer_id is not null"),
    ("mart.b", "amount * rate.per_unit", "rate.per_unit * amount"),
    ("mart.b", "amount * rate.per_unit", "(amount - amount * 0.1) * rate.per_unit + amount * 0.1 * rate.per_unit"),  # more decimals
    ("mart.b", "amount * rate.per_unit", "amount * rate.per_unit / 1", "same", "mart.b.revenue is float [EUR] and was decimal [EUR]"),
    ("mart.c", "day - first_day <= 30", "day <= first_day + 30"),
    ("mart.d", "(net else 0) > 50", "50 < (net else 0)"),
    ("mart.g", "trailing(orders, 7)", "trailing(orders, 7) + 0"),
    ("mart.m", "day + 14", "14 + day"),
    # what one of them stops is in no database that both accept
    ("mart.j", "segment text or ''", "segment text or null", "same", "raw.customers.segment: a row with NULL in it goes on, before it stopped"),
]


def program(change):
    table, old, new = change[:3]
    text = BASE + f"table {table} = {TABLES[table]}\n"
    assert text.count(old) >= 1, (table, old)
    return text, text.replace(old, new, 1)


def ask(change, flags):
    old, new = program(change)
    with tempfile.TemporaryDirectory() as d:
        for n, t in (("old", old), ("new", new)):
            open(f"{d}/{n}.each", "w").write(t)
        t = time.time()
        r = subprocess.run([HERESY, "same", *flags, f"{d}/old.each", "to", f"{d}/new.each"], capture_output=True, text=True)
        return (r.stdout + r.stderr).strip().replace(d + "/", ""), time.time() - t


def main():
    engine, word = sys.argv[1], sys.argv[2] if len(sys.argv) > 2 else ""
    flags = ["--click"] if engine == "click" else []
    start = time.time()
    with tempfile.TemporaryDirectory() as d:  # a change of a program that is refused would say nothing
        open(f"{d}/base.each", "w").write(BASE + "".join(f"table {t} = {q}\n" for t, q in TABLES.items()))
        r = subprocess.run([HERESY, "check", "--lenient", f"{d}/base.each"], capture_output=True, text=True)
        if r.returncode:
            sys.exit(r.stdout)
    all_ = [(c, "other") for c in OTHER] + [(c, c[3] if len(c) > 3 else "same") for c in SAME]
    all_ = [(c, w) for c, w in all_ if word in " ".join(c[:3])]
    with cf.ThreadPoolExecutor(int(os.environ.get("CASES", 6))) as ex:
        told = list(ex.map(lambda c: ask(c[0], flags), all_))
    bad = 0
    for (c, want), (said, secs) in zip(all_, told):
        got = "other" if said.startswith("other numbers") else "same" if said.startswith("the same") else "?"
        good = got == want and all(w in said for w in c[4:])
        if not good or word:
            bad += not good
            print(f"{'ok  ' if good else 'FAIL'} {c[0]}: `{c[1]}` -> `{c[2]}` ({secs:.1f} s)\n     " + said.replace("\n", "\n     "))
    print(f"{engine}: {len(all_) - bad} of {len(all_)} changes judged right, {time.time() - start:.0f} s")
    sys.exit(bad > 0)


main()
