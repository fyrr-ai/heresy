"""The commands that only print: contract, trust, reasons, plan, promises, deploy, mutate, and the exit code of `same`.

commands.py <duck|click> [word in the name]
What `deploy` prints is run by the engine alone, without this compiler, and its tables must be those that `refresh` makes.
"""
import json, os, pathlib, shutil, subprocess, sys, time
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs
from concurrent.futures import ThreadPoolExecutor

from stories import CLICK, DUCK, LANG, WORK, engine, rows, table, want

OLD = """days in 'UTC'
source raw.orders { id int  customer_id int  status state in ('placed', 'paid', 'void')  channel kind in ('web', 'desk') or other
                    currency text  amount decimal [currency]  discount decimal [currency] or null means 0  placed_at time  loaded_at time  arrives by loaded_at }
source raw.rates { currency text  day date  rate decimal [EUR/currency]  loaded_at time  arrives by loaded_at }
source raw.payments { id int  order_id int  amount decimal [EUR]  loaded_at time  arrives by loaded_at }
each rate is one currency, day in raw.rates latest by loaded_at
each payment is one id in raw.payments latest by loaded_at { -> order(order_id)  time day = day(loaded_at)  measure paid = sum(amount) }
each order is one id in raw.orders latest by loaded_at {
  time day = day(placed_at)
  -> rate or wait
  counts when status in ('placed', 'paid') not ('void') because 'finance reports what was ordered' not 'only what was paid' not 'orders in transit'
  net = (amount - discount) * rate.rate
  require amount >= 0 'an order costs something' because 'returns are orders of their own'
  measure orders = count()
  measure revenue = sum(net) because 'discounts are no income'
  measure biggest = max(net)
}
require revenue = paid by order.id within 1 % after 3 days 'the bank has seen the same money' because 'the bank is the witness'
table mart.daily = orders, revenue, waiting(revenue) as waiting by day because 'the board reads it on Mondays'
table mart.monthly = revenue, waiting(revenue) as waiting by month closes after 5 days moves up to 2 %
table mart.best = biggest, waiting(biggest) as waiting by month
table mart.orders = id, day, net of each order
example 'an order in dollars' {
  given raw.orders  id 1, status 'paid', currency 'USD', amount 10, discount null, placed_at '2026-03-01 10:00'
  given raw.rates  currency 'USD', day 2026-03-01, rate 0.5
  then mart.daily  day 2026-03-01, orders 1, revenue 5, waiting 0
}
"""
DATA = (table("orders", id="int", customer_id="int", status="text", channel="text", currency="text", amount="dec", discount="dec?", placed_at="time", loaded_at="time")
        + table("rates", currency="text", day="date", rate="dec", loaded_at="time") + table("payments", id="int", order_id="int", amount="dec", loaded_at="time"))
FIRST = (rows("rates", *[("USD", f"2026-0{m}-{d:02}", 0.5, "2026-01-01") for m in (1, 2, 3) for d in range(1, 28)])
         + rows("orders", *[(i, i % 7, ("placed", "paid", "void")[i % 3 if i % 5 else 0], "web", "USD", i, None if i % 4 else 1, f"2026-0{1 + i % 3}-{1 + i % 27:02} 10:00:00", f"2026-0{1 + i % 3}-{1 + i % 27:02} 11:00:00") for i in range(1, 60)])
         + rows("payments", *[(i, i, (i - (0 if i % 4 else 1)) * 0.5, f"2026-0{1 + i % 3}-{1 + i % 27:02} 12:00:00") for i in range(1, 60) if (i % 3 if i % 5 else 0) != 2]))
ALL = ("mart.daily", "mart.monthly", "mart.best", "mart.orders")


def sql(db, text, fine=True):
    cmd = [DUCK, "-no-agent", "-bail", "-jsonlines", db] if engine == "duck" else [CLICK, "local", "--multiquery", "--session_timezone", "UTC", "--output_format_json_quote_64bit_integers", "0", "--output-format", "JSONEachRow", "--path", db]
    r = subprocess.run(cmd, input=text, capture_output=True, text=True, env={**os.environ, "TZ": "UTC"})
    bad = r.returncode != 0 or "Error" in r.stderr
    if bad and fine: raise Fail("this did not run: " + r.stderr[:900])
    return ([json.loads(l) for l in r.stdout.splitlines() if l.startswith("{")], r.stderr) if not fine else [json.loads(l) for l in r.stdout.splitlines() if l.startswith("{")]


class Fail(Exception): pass


class Box:
    """A folder with programs and a database of its own."""
    def __init__(self, name):
        self.dir = WORK / f"commands_{engine}_{''.join(c if c.isalnum() else '_' for c in name)}"; shutil.rmtree(self.dir, ignore_errors=True); self.dir.mkdir(parents=True)
        self.db = str(self.dir / "db")
        sql(self.db, "create database if not exists raw;" if engine == "click" else "create schema raw;"); sql(self.db, DATA + FIRST)

    def file(self, name, text): (self.dir / f"{name}.each").write_text(text); return str(self.dir / f"{name}.each")

    def run(self, *args, code=None):
        r = subprocess.run([LANG, *args, "--unsaid", *(["--click"] if engine == "click" else [])], capture_output=True, text=True)
        if code is not None and r.returncode != code: raise Fail(f"{args[0]} ended with {r.returncode} and not with {code}: {(r.stdout + r.stderr)[-900:]}")
        return r.stdout + r.stderr


def has(text, *words):
    for w in words:
        if w not in text: raise Fail(f"expected {w!r} in:\n{text[-2600:]}")
def hasnt(text, *words):
    for w in words:
        if w in text: raise Fail(f"did not expect {w!r} in:\n{text[-2600:]}")


def look(db, tables=ALL): return {t: sorted(map(json.dumps, sql(db, f"select * from {t};"))) for t in tables}


TESTS = {}
def test(f): TESTS[f.__name__.replace("_", " ")] = f; return f


@test
def a_reason_comes_back_where_its_definition_is_refused(b):
    t = b.run("check", b.file("p", OLD.replace("not ('void') because", "because")), code=1)
    has(t, "[state]", "its reason: because 'finance reports what was ordered', not 'only what was paid', not 'orders in transit'")
    hasnt(b.run("check", b.file("p", OLD.replace("time day = day(placed_at)", "time day = dai(placed_at)")), code=1), "its reason")


@test
def two_things_that_number_themselves(b):
    t = b.run("check", b.file("p", OLD.replace("-> order(order_id)", "-> order")), code=1)
    has(t, "[one-partner]: the `id` of a payment is its own", "fix: `-> order(order_id)`", "they really share it: `-> order(id)`")
    # they do, and names that speak of the partner need no word
    b.run("check", b.file("p", OLD.replace("-> order(order_id)", "-> order(id)")), code=0)


@test
def one_definition_has_one_reason(b):
    has(b.run("check", b.file("p", OLD.replace("because 'discounts are no income'", "because 'a' because 'b'")), code=1), "one definition has one reason")


@test
def a_rule_that_changed_under_an_old_reason(b):
    old = b.file("old", OLD); stay = "Does the reason still fit?"
    t = b.run("review", old, "to", b.file("new", OLD.replace("in ('placed', 'paid') not ('void')", "in ('paid') not ('placed', 'void')")), code=0)
    has(t, stay, "counts when status in ('paid') not ('placed', 'void')\n        because 'finance reports what was ordered'")
    # a new reason beside the new rule, a new rule without a reason, a new reason alone
    hasnt(b.run("review", old, "to", b.file("new", OLD.replace("in ('placed', 'paid') not ('void') because 'finance reports what was ordered'", "in ('paid') not ('placed', 'void') because 'finance reports what was paid'")), code=0), stay)
    hasnt(b.run("review", old, "to", b.file("new", OLD.replace("max(net)", "min(net)")), code=0), stay)
    t = b.run("review", old, "to", b.file("new", OLD.replace("discounts are no income", "a discount was never ours")), code=0)
    hasnt(t, stay); has(t, "- because 'discounts are no income'", "+ because 'a discount was never ours'", "the same as before: mart.daily")
    # what is taken on trust from now on, and nothing of what was so before
    t = b.run("review", old, "to", b.file("new", OLD.replace("day date  rate decimal [EUR/currency]", "day date  rate decimal [EUR/currency] or null means 1")), code=0)
    has(t, "Taken on trust from now on: no row could show that it is wrong\n    where raw.rates.rate is empty it is read as 1\n"); hasnt(t, "where raw.orders.discount is empty")
    # a `require` is called by its own words
    has(b.run("review", old, "to", b.file("new", OLD.replace("require amount >= 0 'an", "require amount >= 1 'an")), code=0), stay, "because 'returns are orders of their own'")


@test
def the_contract_of_a_table(b):
    p = b.file("p", OLD); t = b.run("contract", "mart.daily", p, code=0)
    has(t, "table mart.daily = orders, revenue, waiting(revenue) as waiting by day\n    because 'the board reads it on Mondays'",
        "counts when status in ('placed', 'paid') not ('void')\n        because 'finance reports what was ordered', not 'only what was paid', not 'orders in transit'",
        "What must hold", "require amount >= 0 'an order costs something'", "require revenue = paid by order.id within 1 % after 3 days",
        "a month is over 35 days after its end: from then on what adds up may move by 1 %", "Agreed examples\n  'an order in dollars'",
        "revenue  decimal [EUR]  adds up", "mart.monthly  (day, net, revenue)", "discount decimal [currency] or null means 0", "where raw.orders.discount is empty it is read as 0")
    # nothing about what it does not use
    hasnt(t, "biggest", "customer_id", "channel")
    t = b.run("contract", "mart.best", p, code=0)
    has(t, "measure biggest = max(net)")
    # the rule about revenue speaks of the same `net`
    has(t, "the bank has seen"); hasnt(t, "Agreed examples")
    has(b.run("contract", "mart.nothing", p, code=1), "there is no `mart.nothing`")


@test
def what_is_taken_on_trust(b):
    t = b.run("check", "--trust", b.file("p", OLD), code=0)
    has(t, "on trust: raw.orders.channel may hold a value that is not listed", "on trust: where raw.orders.discount is empty", "on trust: mart.monthly may move by 2 %")
    hasnt(t, "no rule compares `revenue`")
    t = b.run("check", "--trust", b.file("p", OLD.replace("require revenue = paid by order.id within 1 % after 3 days 'the bank has seen the same money' because 'the bank is the witness'\n", "")), code=0)
    has(t, "no rule compares `revenue` [EUR] with another source")
    t = b.run("check", "--trust", b.file("p", OLD.replace("revenue = paid by order.id", "biggest >= revenue / orders by order.id")), code=0)
    has(t, "compares raw.orders, raw.rates with itself")


@test
def the_exit_code_of_same(b):
    old = b.file("old", OLD); go = lambda a, c, code: b.run("same", old, "to", b.file("new", OLD.replace(a, c)), code=code)
    go("nothing", "nothing", 0)
    go("(amount - discount) * rate.rate", "rate.rate * (amount - discount)", 0)
    go("(amount - discount) * rate.rate", "amount * rate.rate - discount * rate.rate", 0)
    go("max(net)", "min(net)", 2)
    go("  require amount >= 0 'an order costs something' because 'returns are orders of their own'\n", "", 2)
    has(go("within 1 % after 3 days", "within 5 % after 3 days", 2), "`revenue = paid by order.id`: both sides may be 5 % apart, before 1 %")
    has(go("within 1 % after 3 days", "within 1 % after 9 days", 2), "it is asked 9 days later, before 3")
    go("within 1 % after 3 days", "within 0.5 % after 2 days", 0)
    has(go("moves up to 2 %", "moves up to 9 %", 2), "mart.monthly: a month that is over may move by 9 %, before 2 %")
    has(go(" closes after 5 days moves up to 2 %", " closes after 50 days", 2), "a month is over after 50 days, before after 5")
    has(go("require revenue = paid by order.id within 1 % after 3 days 'the bank has seen the same money' because 'the bank is the witness'\n", "", 2), "`revenue = paid by order.id`: nobody asks this any more")


@test
def what_a_change_builds_again(b):
    old = b.file("old", OLD); go = lambda *r: b.run("plan", old, "to", b.file("new", __import__("functools").reduce(lambda t, x: t.replace(*x), r, OLD)), code=0)
    fate = lambda t: {l[:16].strip(): l[16:].strip() for l in t.splitlines() if l.startswith("mart.")}
    f = lambda *r: {l.split("  ")[0]: l.split("  ", 1)[1].strip() for l in go(*r).splitlines()}
    assert set(f().values()) == {"nothing to do"}, f()
    x = f(("max(net)", "min(net)")); assert x["mart.best"] == "built again: biggest, waiting say something else" and x["mart.daily"] == "nothing to do", x
    x = f(("table mart.daily = orders, revenue,", "table mart.daily = orders, revenue as income,"), ("orders 1, revenue 5", "orders 1, income 5")); assert x["mart.daily"] == "revenue is called income now, nothing is built" and x["mart.monthly"] == "nothing to do", x
    x = f(("table mart.best = biggest, waiting(biggest) as waiting by month\n", "table mart.top = biggest, waiting(biggest) as waiting by month\n")); assert x["mart.top"] == "new" and x["mart.best"].startswith("stays as it is"), x
    x = f(("not ('void')", "not ('void')  counts when amount > 5")); assert x["mart.daily"] == "built again: orders, revenue, waiting say something else" and x["mart.orders"] == "shows something else", x


def deployed(b, program, *flags): return b.run("deploy", *flags, *(program if isinstance(program, list) else [program]), code=0)


@test
def the_script_gives_what_a_refresh_gives(b):
    p = b.file("p", OLD); script = deployed(b, p)
    sql(b.db, script); got = look(b.db)
    # twice: now there is something to compare and to exchange
    sql(b.db, script); assert look(b.db) == got
    other = Box("the refresh beside it"); other.run("refresh", "--db=" + other.db, p, code=0); kept = look(other.db)
    assert got == kept, (got, kept)
    assert all(got.values())
    left = [r for r in sql(b.db, "select table_name as n from information_schema.tables where table_schema = 'mart';")]
    assert sorted(r["n"] for r in left) == ["best", "daily", "monthly", "orders"], left


@test
def a_second_refresh_with_nothing_new(b):
    """The rules about numbers are remembered beside the tables, and they are no table that has gone."""
    f = b.file("p", OLD); b.run("refresh", "--accept", f"--db={b.db}", f, code=0)
    hasnt(b.run("refresh", "--accept", f"--db={b.db}", f, code=0), "in these files any more")


@test
def the_script_stops_before_anything_changes(b):
    p = b.file("p", OLD); script = deployed(b, p); sql(b.db, script); was = look(b.db)
    def stops(name, broken, words, script=script):
        c = Box(name); sql(c.db, script); sql(c.db, broken); _, said = sql(c.db, script, fine=False)
        has(said, words); assert look(c.db) == was, name
    stops("a new status", rows("orders", (100, 1, "lost", "web", "USD", 5, None, "2026-03-20 10:00:00", "2026-03-20 11:00:00")), "raw.orders.status has a value that nobody has described")
    stops("below zero", rows("orders", (100, 1, "paid", "web", "USD", -5, None, "2026-03-20 10:00:00", "2026-03-20 11:00:00")), "an order costs something")
    stops("paid twice", rows("payments", (200, 1, 7, "2026-02-02 12:00:00")), "the bank has seen the same money")
    stops("a month that was over", rows("orders", (300, 1, "paid", "web", "USD", 5000, None, "2026-01-20 10:00:00", "2026-03-20 11:00:00")) + rows("payments", (300, 300, 2500, "2026-03-20 11:00:00")), "moves in a month that was over")


@test
def a_change_builds_only_what_it_changes(b):
    old = b.file("old", OLD); sql(b.db, deployed(b, old)); was = look(b.db)
    script = deployed(b, [old, "to", b.file("new", OLD.replace("max(net)", "min(net)"))])
    hasnt(script, "mart.daily", "mart.monthly__new"); has(script, "best__new")
    sql(b.db, script); now = look(b.db)
    assert now["mart.best"] != was["mart.best"] and all(now[t] == was[t] for t in ALL if t != "mart.best")
    # a month may move because its definition did: a person has seen that
    script = deployed(b, [old, "to", b.file("new", OLD.replace("(amount - discount)", "(amount - 2 * discount)").replace("within 1 %", "within 100 %"))])
    sql(b.db, script); assert look(b.db)["mart.monthly"] != was["mart.monthly"]
    # other rows count: the table that lists them has to follow
    script = deployed(b, [old, "to", b.file("new", OLD.replace("in ('placed', 'paid') not ('void')", "in ('paid') not ('placed', 'void')").replace("within 1 %", "within 100 %"))])
    sql(b.db, script); assert 0 < len(look(b.db)["mart.orders"]) < len(was["mart.orders"])


@test
def promises_are_queries_that_find_nothing(b):
    p = b.file("p", OLD); text = b.run("promises", p, code=0); assert not sql(b.db, text), sql(b.db, text)
    has(text, "-- stop: raw.orders.status has a value that nobody has described", "-- stop: two different rows of raw.orders claim to be the latest", "-- stop: an order costs something", "-- stop: the bank has seen the same money")
    sql(b.db, rows("orders", (100, 1, "lost", "web", "USD", -5, None, "2026-03-20 10:00:00", "2026-03-20 11:00:00")))
    found = sql(b.db, text); assert len(found) == 2, found
    # what is new is judged by what was there: twenty orders of one load without a customer
    assert "every new row is empty" not in text
    new = b.run("promises", "--since=2026-03-21T00:00", p, code=0); has(new, "raw.orders.amount jumped")
    sql(b.db, rows("orders", *[(400 + i, 1, "paid", "web", "USD", 100 * i, None, "2026-03-22 10:00:00", "2026-03-22 11:00:00") for i in range(1, 30)]))
    found = sql(b.db, new); assert any("median_now" in r for r in found), found


@test
def which_rules_hold_for_all_data(b):
    more = OLD.replace("  measure biggest = max(net)\n", "  measure biggest = max(net)\n  measure gross = sum(amount * rate.rate)\n  measure off = sum(discount * rate.rate)\n  measure large = count() where amount > 100\n")
    dear = more.replace("in raw.rates latest by loaded_at", "in raw.rates latest by loaded_at { require rate > 0 'a price' }")
    fate = lambda text, base=more: b.run("prove", b.file("p", base + f"require {text} 'because of this'\n"), code=0).strip().split("\n")[-2].split(":")[0]
    all_data, ask = "holds for every database that keeps the promises", "only the data can say"
    for text, want in (("revenue = gross - off by day", all_data), ("gross - off - revenue = 0 by month", all_data), ("revenue = gross by day", ask), ("large <= orders by day", all_data), ("orders <= large by day", ask),
                       ("gross >= 0 by day", ask), ("revenue >= 0 by day", ask), ("orders >= 0 by month", all_data), ("revenue = paid by order.id within 1 %", ask)):
        assert fate(text) == want, text
    # a rate below zero would do it: what the promise about it is good for
    assert fate("gross >= 0 by day", dear) == all_data and fate("revenue >= 0 by day", dear) == ask


@test
def small_mistakes_on_purpose(b):
    t = b.run("mutate", b.file("p", OLD), code=0)
    has(t, "small mistakes, one at a time", "cannot be written: the checker refuses them", "are noticed by an agreed example", "would pass, and no example says anything:", "each order biggest\n    `min(net)` instead of `max(net)` moves mart.best")
    # an example that speaks of it notices it
    more = OLD + "example 'the largest one' {\n  given raw.orders  id 1, status 'paid', currency 'EUR', amount 10, discount 0, placed_at '2026-03-01 10:00'\n  given raw.orders  id 2, status 'paid', currency 'EUR', amount 30, discount 0, placed_at '2026-03-02 10:00'\n  given raw.rates  currency 'EUR', day 2026-03-01, rate 1\n  given raw.rates  currency 'EUR', day 2026-03-02, rate 1\n  then mart.best  month 2026-03-01, biggest 30\n}\n"
    hasnt(b.run("mutate", b.file("p", more), code=0), "`min(net)` instead of `max(net)`")
    has(b.run("mutate", "--rows", b.file("p", OLD), code=0), "raw.orders")


def fails(b, script, *words):
    """The script ends with an error that says why."""
    _, said = sql(b.db, script, fine=False); has(said, *words)


@test
def a_flag_that_nobody_knows(b):
    has(b.run("check", "--strikt", b.file("p", OLD), code=1), "there is no `--strikt`")


@test
def every_decision_with_its_reason(b):
    t = b.run("decisions", b.file("p", OLD + TEXT), code=0)
    has(t, "counts when status in ('placed', 'paid') not ('void')", "finance reports what was ordered", "nobody says why", "the text behind basket", "where amount > 5", "only rows with a partner in `r`")


# rows of a query: SQL answers the same questions
TEXT = """each basket is one oid from sql\"\"\"
  select o.id as oid, max(r.rate) as rate
  from raw.orders as o join raw.rates as r on r.currency = o.currency
  where amount > 5
  group by o.id\"\"\" { oid int  rate float } because 'orders above 5 are the ones that are packed by hand' {
  measure baskets = count()
}
table mart.baskets = baskets by oid
"""


@test
def a_script_takes_a_first_look(b):
    script = b.run("deploy", b.file("p", OLD + TEXT), code=0)
    has(script, "-- a first look: is that right?", "-- everything is in its place. What the texts of SQL leave out")
    said = "\n".join(r.get("says", "") for r in sql(b.db, script))
    has(said, "mart.daily: ", "basket: of 4779 rows are left out: 405 by `amount > 5`", "basket: the join with `r` makes 4779 rows out of 59")


@test
def a_program_that_breaks_a_rule_is_not_deployed(b):
    old = b.file("old", OLD); new = b.file("new", OLD.replace("not ('void') because", "because"))
    for words in (("deploy", old, "to", new), ("deploy", new), ("review", old, "to", new)):
        has(b.run(*words, code=1), "[state]")


@test
def a_script_beside_names_of_its_own(b):
    """The checks put `version` and `row_count` beside the key, and here the key is called so."""
    NAMES = """source raw.sizes { id int  version text  row_count int  size int  stamp time  arrives by stamp }
each build is one id, version, row_count in raw.sizes latest by stamp { measure size_now = sum(size) }
table mart.sizes = size_now by build.id, build.version
"""
    p = b.file("p", NAMES); script = deployed(b, p)
    sql(b.db, table("sizes", id="int", version="text", row_count="int", size="int", stamp="time") + rows("sizes", (1, "a", 1, 10, "2026-03-01"), (1, "b", 1, 20, "2026-03-01")))
    sql(b.db, script); assert sorted(json.loads(r)["size_now"] for r in look(b.db, ["mart.sizes"])["mart.sizes"]) == [10, 20]
    sql(b.db, rows("sizes", (1, "a", 1, 11, "2026-03-01"))); fails(b, script, "two different rows of raw.sizes claim to be the latest of one build")


@test
def another_clock(b):
    """Neon 01: the moment of the run comes from another table."""
    CLOCK = """days in 'UTC'
now = raw.one.now
source raw.one { now time  arrives by now }
source raw.two { now time  arrives by now }
source raw.orders { id int  placed_at time  loaded_at time  arrives by loaded_at  ignores customer_id, status, channel, currency, amount, discount }
each order is one id in raw.orders latest by loaded_at { time day = day(placed_at)  counts when day <= day(now)  measure n = count() }
table mart.t = n by day
"""
    sql(b.db, table("one", now="time") + table("two", now="time") + rows("one", ("2026-02-01 12:00:00",)) + rows("two", ("2026-02-20 12:00:00",)))
    old, new = b.file("old", CLOCK), b.file("new", CLOCK.replace("raw.one.now", "raw.two.now"))
    has(b.run("plan", old, "to", new, code=0), "mart.t"); hasnt(b.run("plan", old, "to", new, code=0), "nothing to do")
    b.run("same", old, "to", new, code=2)
    sql(b.db, deployed(b, old)); few = look(b.db, ["mart.t"])["mart.t"]
    sql(b.db, deployed(b, [old, "to", new])); assert len(look(b.db, ["mart.t"])["mart.t"]) > len(few) > 0
    # Neon 02: a clock without a row, and one with two
    p = b.file("p", CLOCK); empty = "delete from raw.one where true;" if engine == "duck" else "truncate table raw.one;"
    sql(b.db, empty); found = sql(b.db, b.run("promises", p, code=0)); assert found, "an empty clock is no broken promise"
    fails(b, deployed(b, p), "raw.one")
    sql(b.db, rows("one", ("2026-02-01 12:00:00",), ("2026-02-02 12:00:00",))); assert sql(b.db, b.run("promises", p, code=0)), "a double clock is no broken promise"


@test
def a_name_and_a_month_at_once(b):
    """Astra 09: a column is renamed, and a month that was over moves in the same change."""
    old = b.file("old", OLD); sql(b.db, deployed(b, old)); was = look(b.db)
    sql(b.db, rows("orders", (300, 1, "paid", "web", "USD", 5000, None, "2026-01-20 10:00:00", "2026-03-20 11:00:00")) + rows("payments", (300, 300, 2500, "2026-03-20 11:00:00")))
    script = deployed(b, [old, "to", b.file("new", OLD.replace("table mart.monthly = revenue,", "table mart.monthly = revenue as income,"))])
    fails(b, script, "moves in a month that was over"); assert look(b.db) == was


@test
def two_numbers_exchange_their_names(b):
    """Every value stands under the name of the other one, and that is no month that has moved."""
    of = lambda a, c: OLD.replace("mart.monthly = revenue, waiting(revenue) as waiting by", f"mart.monthly = revenue as {a}, waiting(revenue) as {c} by")
    read = lambda a, c: [(r["month"], r[a], r[c]) for r in map(json.loads, look(b.db, ["mart.monthly"])["mart.monthly"])]
    old, new = b.file("old", of("booked", "open")), b.file("new", of("open", "booked"))
    sql(b.db, deployed(b, old)); was = read("booked", "open"); assert len(was) == 3 and all(x != y for _, x, y in was), was
    sql(b.db, deployed(b, [old, "to", new])); now = read("open", "booked"); assert now == was, (now, was)
    # and a month that does move is still found
    sql(b.db, rows("orders", (300, 1, "paid", "web", "USD", 5000, None, "2026-01-20 10:00:00", "2026-03-20 11:00:00")) + rows("payments", (300, 300, 2500, "2026-03-20 11:00:00")))
    fails(b, deployed(b, [new, "to", old]), "moves in a month that was over"); assert read("open", "booked") == was


@test
def promises_run_as_they_are_printed(b):
    """Neon 03: a partner that has to be there and is not; words of the engine that a rule needs."""
    LINK = """source raw.c { cid int  name text  loaded_at time  arrives by loaded_at }
source raw.o { id int  cid int  amt decimal [EUR]  day date  loaded_at time  arrives by loaded_at }
each c is one cid in raw.c latest by loaded_at
each o is one id in raw.o latest by loaded_at { -> c  time day  ok bool = %s  require ok 'positive'  measure rev = sum(amt) }
table mart.t = rev by day
""" % ("duck.pos(amt)" if engine == "duck" else "click.pos(amt)")
    LINK = ('session duck"""CREATE OR REPLACE TEMP MACRO pos(x) AS x > 0;"""\n' if engine == "duck" else 'session click"""CREATE OR REPLACE FUNCTION pos AS (x) -> x > 0;"""\n') + LINK
    sql(b.db, table("c", cid="int", name="text", loaded_at="time") + table("o", id="int", cid="int", amt="dec", day="date", loaded_at="time") + rows("c", (1, "Ada", "2026-03-01 10:00:00")) + rows("o", (1, 999, 10, "2026-03-01", "2026-03-01 10:00:00"), (2, 1, -5, "2026-03-01", "2026-03-01 10:00:00")))
    found = sql(b.db, b.run("promises", b.file("p", LINK), code=0)); assert len(found) == 2, found


@test
def nothing_is_left_where_the_first_script_stops(b):
    """Neon 04: the rule about money is broken from the first day on."""
    sql(b.db, rows("payments", (200, 1, 700, "2026-02-02 12:00:00")))
    fails(b, deployed(b, b.file("p", OLD)), "the bank has seen the same money")
    left = [r["n"] for r in sql(b.db, "select table_name as n from information_schema.tables where table_schema = 'mart';")]
    # on ClickHouse the new tables stay beside, for whoever wants to see what is wrong with them
    assert all(n.endswith("__new") for n in left) and (engine == "click" or not left), left


@test
def ninety_tables_at_once(b):
    """The benchmark of the side chat has 300. The first look was one statement: ClickHouse takes no more than 256 KB at once, and DuckDB planned it for 14 seconds."""
    more = "".join(f"table mart.d{i} = orders, revenue, waiting(revenue) as waiting by day, channel\n" for i in range(90))
    script = deployed(b, b.file("p", OLD + more)); sql(b.db, script)
    assert len(script) > 300_000 and max(map(len, script.split(";\n"))) < 100_000, (len(script), max(map(len, script.split(";\n"))))
    assert sql(b.db, "select count(*) as n from mart.d89;")[0]["n"] == sql(b.db, "select count(*) as n from mart.d0;")[0]["n"] > 0


@test
def a_reader_that_stops_early(b):
    """The side chat's README: the database stops at a broken rule while the script is still being printed. It has said why; the compiler has nothing to add."""
    p = subprocess.Popen([LANG, "deploy", "--unsaid", *(["--click"] if engine == "click" else []), b.file("p", OLD)], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    p.stdout.close(); said = p.stderr.read(); p.wait()
    assert not said, said
    assert p.returncode == 141, p.returncode


@test
def an_object_is_filled_and_filled_again(b):
    """Neon 05: what stands behind `then` runs, and the script can run twice."""
    if engine == "duck":
        thing = 'object house.sizes = duck"""CREATE SCHEMA IF NOT EXISTS house; CREATE TABLE IF NOT EXISTS house.sizes (oid BIGINT, size BIGINT)""" follows raw.orders then duck"""DELETE FROM house.sizes; INSERT INTO house.sizes SELECT id, count(*) FROM raw.orders GROUP BY id"""\n'
    else:
        thing = 'object house.sizes = click"""CREATE TABLE IF NOT EXISTS house.sizes (oid Int64, size UInt64) ENGINE = MergeTree ORDER BY oid""" follows raw.orders then click"""TRUNCATE TABLE house.sizes; INSERT INTO house.sizes SELECT id, count() FROM raw.orders GROUP BY id"""\n'
        sql(b.db, "create database house;")
    script = deployed(b, b.file("p", OLD + thing)); count = lambda: sql(b.db, "select count(*) as n from house.sizes;")[0]["n"]
    sql(b.db, script); assert count() == 59, count()
    sql(b.db, script); assert count() == 59, count()


if __name__ == "__main__":
    t = time.time()
    names = [n for n in TESTS if all(w in n for w in want)]
    def one(n):
        try: TESTS[n](Box(n)); return "ok"
        except Fail as e: return str(e)
        except AssertionError as e: return "not so: " + repr(e.args)[:1800]
    with ThreadPoolExecutor(int(os.environ.get("CASES", "4"))) as pool: results = list(zip(names, pool.map(one, names)))
    for n, r in results: print(f"  {'ok  ' if r == 'ok' else 'FAIL'} {n}" + ("" if r == "ok" else "\n       " + r.replace("\n", "\n       ")))
    good = sum(r == "ok" for _, r in results)
    print(f"{engine}: {good} of {len(results)} commands do what they say, {time.time() - t:.0f} s"); sys.exit(good != len(results))
