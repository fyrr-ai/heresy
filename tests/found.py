"""Mistakes that were once in this compiler, each as a story that would find it again. Most were found by outside models that looked for wrong numbers.

found.py <duck|click> [word in the name]
"""
import os

from stories import engine, main, rows, story, table

# the clock of the machine is no part of a program: every story runs on a computer in Tokyo
os.environ["TZ"] = "Asia/Tokyo"

SALES = """
days in 'UTC'
source raw.sales { id int  shop int  day date  seen time  name text  n int  amount decimal [EUR]  cost decimal [EUR]  stamp time  arrives by stamp }
each sale is one id in raw.sales latest by stamp { time day  VALUES
  measure sales = count()  measure revenue = sum(amount)  measure profit = sum(amount - cost) }
"""
sales = lambda values="", tables="table mart.t = sales by day": SALES.replace("VALUES", values) + tables
T = table("sales", id="int", shop="int", day="date", seen="time", name="text", n="int", amount="dec", cost="dec", stamp="time")
one = lambda id, shop=1, day="2026-03-01", seen="2026-03-01 23:30:00", name="a", n=1, amount=10, cost=4, stamp="2026-03-01 23:45:00": (id, shop, day, seen, name, n, amount, cost, stamp)
THREE = ("load", T + rows("sales", one(1), one(2, 2, amount=20), one(3, 2, "2026-03-02", amount=30)))
see = lambda what, want, order="1, 2": ("see", f"select {what} from mart.t order by {order}", want)

# ---- a definition that changed, and nobody noticed ----
MARGIN = "measure margin = case when revenue > 0 then profit / revenue end\ntable mart.t = day_, margin by day as day_".replace("day_, margin by day as day_", "margin, case when sales > 5 then 0 else profit end as p by day")
story("another number inside of a condition over groups", [sales("", MARGIN), sales("", MARGIN).replace("sum(amount - cost)", "sum(amount - 2 * cost)")],
      THREE, ("refresh", None), ("says", "same", "other numbers in mart.t"), ("program", 1), ("refresh", "mart_t" if engine == "click" else "mart.t"), see("cast(p as int)", [[14], [22]], "day"))
for word, test in (("between", "sum(line.value) between 10 and 30"), ("one of", "sum(line.value) in (10, 30)"), ("nothing", "max(line.value) is null"), ("not", "not (sum(line.value) = 10)")):
    LINES = ("source raw.lines { sale_id int  no int  price decimal [EUR]  stamp time  arrives by stamp }\n" + sales(f"few = {test}  measure few = count() where few", "table mart.t = few, sales by day")
             + "\neach line is one sale_id, no in raw.lines latest by stamp { -> sale(sale_id)  value = case when price > 5 then price else null end FACTOR }")
    story(f"another value in a sum that a condition asks: {word}", [LINES.replace(" FACTOR", "").replace("else null end", "else 0 end"), LINES.replace(" FACTOR", "").replace("else null end", "else 0 end").replace("then price", "then price * 3")],
          ("load", T + rows("sales", one(1), one(2, 2)) + table("lines", sale_id="int", no="int", price="dec", stamp="time") + rows("lines", (1, 1, 10, "2026-03-01"), (2, 1, 10, "2026-03-01"), (2, 2, 20, "2026-03-01"))), ("refresh", None),
          ("program", 1), ("refresh", None))
story("a list of rows whose rule changed", [sales("counts when n > 0", "table mart.t = id, amount of each sale"), sales("counts when n > 1", "table mart.t = id, amount of each sale")],
      ("load", T + rows("sales", one(1), one(2, n=2))), ("refresh", None), ("says", "same", "other numbers in mart.t"), ("program", 1), ("refresh", None), see("id", [[2]], "1"))
story("new rows are found by another column", [sales(), sales().replace("arrives by stamp", "arrives by seen")], THREE, ("refresh", None), ("program", 1), ("refresh", None),
      ("load", rows("sales", one(4, seen="2026-03-05 10:00:00", stamp="2026-02-01 10:00:00"))), ("refresh", None), see("sales", [[3], [1]], "day"))
story("a table that was away for a while", [sales("", "table mart.t = sales by day\ntable mart.u = revenue by day"), sales("", "table mart.u = revenue by day")],
      THREE, ("refresh", None), ("program", 1), ("load", rows("sales", one(4, stamp="2026-03-04 10:00:00"))), ("refresh", None), ("program", 0), ("refresh", None), see("sales", [[3], [1]], "day"),
      ("load", rows("sales", one(5, stamp="2026-03-05 10:00:00"))), ("refresh", None), see("sales", [[4], [1]], "day"))

# ---- whole numbers and fractions ----
story("fractions of whole numbers", sales("half = greatest(n, 0.5)  measure halves = count() * 0.5  measure tax = sum(n) * 1.21  measure low = sum(half)", "table mart.t = halves, tax, low by day"),
      ("load", T + rows("sales", one(1), one(2, n=0), one(3))), ("refresh", None), see("cast(halves * 100 as int), cast(tax * 100 as int), cast(low * 100 as int)", [[150, 242, 250]], "1"))
story("a level by its largest value", """
source raw.stock { shop int  day date  pieces int [piece] at day  stamp time  arrives by stamp }
each count is one shop, day in raw.stock latest by stamp { time day  measure most = max(pieces) at last day per shop  measure pieces = sum(pieces) at last day per shop }
table mart.t = most, pieces by month""", ("load", table("stock", shop="int", day="date", pieces="int", stamp="time") + rows("stock", (1, "2026-03-01", 9, "2026-03-01"), (1, "2026-03-02", 5, "2026-03-01"), (2, "2026-03-02", 3, "2026-03-01"))),
      ("refresh", None), see("most, pieces", [[5, 8]], "1"))
story("the last level of a part of the key", """
source raw.stock { shop int  item int  day date  pieces int [piece] at day  stamp time  arrives by stamp }
each count is one shop, item, day in raw.stock latest by stamp { time day  measure pieces = sum(pieces) at last day per shop }
table mart.t = pieces by month""", ("refused", "level"))
story("a price for each invoice", """
source raw.fees { id int  bills int [invoice]  fee decimal [EUR/invoice]  stamp time  arrives by stamp }
each fee is one id in raw.fees latest by stamp { measure fees = sum(fee) }
table mart.t = fees""", ("refused", "adds-up"))
story("a price times what it is the price of", """
source raw.fees { id int  bills int [invoice]  fee decimal [EUR/invoice]  stamp time  arrives by stamp }
each fee is one id in raw.fees latest by stamp { measure fees = sum(fee * bills) }
table mart.t = fees""", ("load", table("fees", id="int", bills="int", fee="dec", stamp="time") + rows("fees", (1, 3, 2, "2026-03-01"), (2, 1, 5, "2026-03-01"))), ("refresh", None), see("cast(fees as int)", [[11]], "1"))
story("the sum of numbers that are names", sales("measure ids = sum(id)", "table mart.t = ids by day"), ("refused", "adds-up"))

# ---- words, names, order ----
story("a stroke that is no comment, and one that is bent the other way", sales(r"kind = case name when 'a--b' then 'dash' when 'a\b' then 'back' else 'other' end", "table mart.t = sales by kind").replace("name text", r"name kind in ('a--b', 'a\b') or other"),
      ("load", T + rows("sales", one(1, name="a--b")) + r"insert into raw.sales values (2, 1, '2026-03-01', '2026-03-01 23:30:00', 'a\b', 1, 10, 4, '2026-03-01 23:45:00');".replace("\\", "\\\\" if engine == "click" else "\\")
       ), ("refresh", None), see("kind, sales", [["back", 1], ["dash", 1]]))
story("the text of a review is not cut off", [sales("kind = case name when 'a--b' then 'dash' else 'other' end", "table mart.t = sales by kind"), sales("kind = case name when 'a--b' then 'line' else 'other' end", "table mart.t = sales by kind")],
      ("says", "review", "when 'a--b' then 'line' else 'other' end"))
story("a number with the name of its column", sales("measure amount = sum(amount)", "table mart.t = amount, amount / sales as each_ by day"), THREE, ("refresh", None), see("cast(amount as int)", [[30], [30]], "day"))
story("the first of two at the same moment", sales("first_n = first(n) per shop by seen  place = row(id) per shop by seen", "table mart.t = id, first_n, place of each sale"),
      ("load", T + rows("sales", one(5, n=50), one(4, n=40))), ("refresh", None), see("id, first_n, place", [[4, 40, 1], [5, 40, 2]]),
      ("load", rows("sales", one(3, n=30, stamp="2026-03-02 10:00:00"), one(9, n=90, stamp="2026-03-02 10:00:00"))), ("refresh", None), see("id, first_n, place", [[3, 30, 1], [4, 30, 2], [5, 30, 3], [9, 30, 4]]))
story("the first one without an order", sales("first_n = first(n) per shop", "table mart.t = id, first_n of each sale"), ("refused", "`first` needs an order"))
story("a function that nobody described", sales("typical = median(n)", "table mart.t = id, typical of each sale"), ("refused", "there is no function `median`"))
story("a rule that looks at the rows that count", sales("counts when row(id) per shop by seen = 1"), ("refused", "one-value"))

# ---- things that lead to themselves ----
PEOPLE = """
source raw.people { id int  boss_id int or null means none  name text  stamp time  arrives by stamp }
each person is one id in raw.people latest by stamp { boss -> person(boss_id) or missing  boss_name = boss.name else 'nobody'  staff = count(person.boss)  measure people = count() }
table mart.t = id, boss_name of each person"""
story("everybody has a boss of the same kind", PEOPLE.replace("  staff = count(person.boss)", ""),
      ("load", table("people", id="int", boss_id="int?", name="text", stamp="time") + rows("people", (1, None, "Ada", "2026-03-01"), (2, 1, "Bob", "2026-03-01"), (3, 2, "Cyd", "2026-03-01"))), ("refresh", None),
      see("id, boss_name", [[1, "nobody"], [2, "Ada"], [3, "Bob"]]), ("load", rows("people", (2, 1, "Ben", "2026-03-02"))), ("refresh", None), see("id, boss_name", [[1, "nobody"], [2, "Ada"], [3, "Ben"]]))
story("two things that lead to each other", """
source raw.teams { team_id int  lead_id int  title text  stamp time  arrives by stamp }
source raw.staff { staff_id int  team_id int  name text  stamp time  arrives by stamp }
each team is one team_id in raw.teams latest by stamp { -> member(lead_id) or missing  lead = member.name else 'nobody' }
each member is one staff_id in raw.staff latest by stamp { -> team or missing  title = team.title else 'none'  chief = team.lead else 'nobody'  measure members = count() }
table mart.t = staff_id, title, chief of each member""",
      ("load", table("teams", team_id="int", lead_id="int", title="text", stamp="time") + table("staff", staff_id="int", team_id="int", name="text", stamp="time")
       + rows("teams", (1, 11, "red", "2026-03-01"), (2, 13, "blue", "2026-03-01")) + rows("staff", (11, 1, "Ada", "2026-03-01"), (12, 1, "Bob", "2026-03-01"))), ("refresh", None),
      see("staff_id, title, chief", [[11, "red", "Ada"], [12, "red", "Ada"]]), ("load", rows("staff", (11, 2, "Eve", "2026-03-02"), (13, 2, "Dan", "2026-03-02"))), ("refresh", None),
      see("staff_id, title, chief", [[11, "blue", "Dan"], [12, "red", "Eve"], [13, "blue", "Dan"]]))

# ---- what is written, and what stops ----
story("an export is written like a table", sales("", "export files.t = id, amount of each sale\nexport files.d = sales by day"), THREE, ("refresh", None), ("see", "select id from files.t order by id", [[1], [2], [3]]),
      ("load", rows("sales", one(4, stamp="2026-03-04 10:00:00"))), ("refresh", None), ("see", "select sales from files.d order by day", [[3], [1]]))
story("an example with a column that is not there", sales("", "table mart.t = sales by day\nexample 'wrong' { given raw.sales  id 1, shops 1  then mart.t  day 2026-03-01, sales 1 }"), ("says", "test", "`raw.sales` has no column `shops`"))
story("a source that only a text reads", """
source raw.shops { shop int  size state in ('small', 'large')  stamp time  arrives by stamp }
each kind is one size from click\"\"\"select size, count() as shops from raw.shops group by size\"\"\" { size text  shops int } { measure all_shops = sum(shops) }
table mart.t = all_shops by size""", ("load", table("shops", shop="int", size="text", stamp="time") + rows("shops", (1, "small", "2026-03-01"))), ("refresh", None),
      ("load", rows("shops", (2, "tiny", "2026-03-02"))), ("stops", "raw.shops.size has a value that nobody has described"), on=("click",))
KINDS = """
source raw.shops { shop int  size kind in ('small', 'large')OTHER  stamp time  arrives by stamp }
each shop is one shop in raw.shops latest by stamp { measure shops = count() }
table mart.t = shops by sizes""".replace("by sizes", "by size")
story("a new kind of shop in an open list", KINDS.replace("OTHER", " or other"), ("load", table("shops", shop="int", size="text", stamp="time") + rows("shops", (1, "small", "2026-03-01"))), ("refresh", None),
      ("load", rows("shops", (2, "tiny", "2026-03-02"))), ("refresh", None), see("size, shops", [["small", 1], ["tiny", 1]]))
story("a closed list that may be empty", KINDS.replace("OTHER", " or '' means 'none'").replace("'large')", "'large', 'none')"), ("load", table("shops", shop="int", size="text", stamp="time") + rows("shops", (1, "small", "2026-03-01"))), ("refresh", None),
      ("load", rows("shops", (2, "", "2026-03-02"))), ("refresh", None), see("size, shops", [["none", 1], ["small", 1]]), ("load", rows("shops", (3, "tiny", "2026-03-03"))), ("stops", "raw.shops.size has a value that nobody has described"))

# --- the third review (Astra A01 to A11, Neon N01 to N15); what is about scripts and exit codes stands in commands.py and held.py ---
FLOATS = """
source raw.sales { id int  f float  day date  stamp time  arrives by stamp }
each sale is one id in raw.sales latest by stamp { time day  v = case when (f / 49) * 49 >= f then 1 else 0 end  measure s = sum(v)  measure c = count() }
table mart.t = s, c by day
require s = c by day 'there and back'"""
def floats(*some): return table("sales", id="int", f="=DOUBLE" if engine == "duck" else "=Float64", day="date", stamp="time") + rows("sales", *some)
story("a number that does not come back from a division", [FLOATS, FLOATS.replace(">= f", "<= f")],                                                                             # A01, N14
      ("load", floats((1, 1.0, "2026-03-01", "2026-03-01"))), ("says", "prove", "only the data can say"), ("says", "same", "tried and not proven"), ("stops", "there and back"), ("program", 1), ("refresh", None))
story("a day that is counted without anybody asking for it", """
source raw.sales { id int  stamp time  arrives by stamp }
each sale is one id in raw.sales { measure n = count() }
table mart.t = n""", ("load", table("sales", id="int", stamp="time") + rows("sales", (1, "2026-03-01"))), ("refresh", None), ("see", "select n from mart.t", [[1]]))              # A03
CLOCKS = """
source raw.clock { early time  late time }
now = raw.clock.WHICH
source raw.sales { id int  day date  stamp time  arrives by stamp }
each sale is one id in raw.sales { time day  counts when day <= day(now)  measure n = count() }
days in 'UTC'
table mart.t = n by day"""
CLOCK = table("clock", early="time", late="time") + table("sales", id="int", day="date", stamp="time") + rows("sales", (1, "2026-03-01", "2026-03-01"), (2, "2026-03-05", "2026-03-01"))
story("another clock", [CLOCKS.replace("WHICH", "early"), CLOCKS.replace("WHICH", "late")], ("load", CLOCK + rows("clock", ("2026-03-01 12:00:00", "2026-03-10 12:00:00"))),        # A04, N01
      ("says", "same", "other numbers in mart.t"), ("says", "plan", "built again"), ("refresh", None), ("see", "select count(*) from mart.t", [[1]]), ("program", 1), ("refresh", None), ("see", "select count(*) from mart.t", [[2]]))
story("a clock without a time", CLOCKS.replace("WHICH", "early"), ("load", CLOCK), ("says", "promises", "raw.clock.early is the clock of this program: it must hold one time"), ("stops", "raw.clock"))   # N02
AGE = """
source raw.rates { k int  tick time  v int  stamp time  arrives by stamp }
source raw.sales { id int  k int  tick time  stamp time  arrives by stamp }
each rate is one k, tick in raw.rates
each sale is one id in raw.sales { -> rate as of tick up to DAYS days or wait  measure n = max(rate.v) }
table mart.t = complete(n) as n"""
def ages(tick): return table("rates", k="int", tick="time", v="int", stamp="time") + table("sales", id="int", k="int", tick="time", stamp="time") + rows("rates", (1, "2026-01-01 00:00:00", 7, "2026-01-01")) + rows("sales", (1, 1, tick, "2026-01-06"))
story("four days and half a second", AGE.replace("DAYS", "4"), ("load", ages("2026-01-05 00:00:00.500")), ("refresh", None), ("see", "select n from mart.t", [[None]]))               # A11
story("four days, and not more", [AGE.replace("DAYS", "4"), AGE.replace("DAYS", "3")], ("says", "same", "other numbers in mart.t"),                                                # A06
      ("load", ages("2026-01-05 00:00:00")), ("refresh", None), ("see", "select n from mart.t", [[7]]), ("program", 1), ("refresh", None), ("see", "select n from mart.t", [[None]]))
story("nothing and 0 are one key", """
source raw.sales { id int or null means 0  stamp time  arrives by stamp }
each sale is one id in raw.sales latest by stamp { measure n = count() }
table mart.t = n by id""", ("load", table("sales", id="int?", stamp="time") + rows("sales", (0, "2026-01-01"), (None, "2026-01-02"))), ("refresh", None), ("see", "select id, n from mart.t", [[0, 1]]))   # A07
story("NULL is no empty text", """
source raw.sales { id int  x text or '' means 'cash'  stamp time  arrives by stamp }
each sale is one id in raw.sales { measure n = count() }
table mart.t = n by x""", ("load", table("sales", id="int", x="text?", stamp="time") + rows("sales", (1, None, "2026-01-01"))), ("stops", "has NULL in a column that says only `or ''`"))                  # A08
RENAMED = """
source raw.sales { id int  day date  x int  stamp time  arrives by stamp }
each sale is one id in raw.sales { time day  measure n = sum(x) }
table mart.t = n NAME by month"""
story("a month that is over, under a new name", [RENAMED.replace("NAME", ""), RENAMED.replace("NAME", "as net")],                                                                   # A09
      ("load", table("sales", id="int", day="date", x="int", stamp="time") + rows("sales", (1, "2026-01-01", 10, "2026-04-01"))), ("refresh", None, "--now=2026-04-01T08:00"),
      ("load", rows("sales", (2, "2026-01-02", 10, "2026-04-02"))), ("program", 1), ("stops", "net from 2026-01-01: 10 becomes 20", "--now=2026-04-02T08:00"))
story("an amount and a rate inside of a text", """
source raw.sales { id int  currency text  amount decimal [currency]  day date  stamp time  arrives by stamp }
source raw.rates { currency text  day date  rate decimal [EUR/currency]  stamp time  arrives by stamp }
each rate is one currency, day in raw.rates latest by stamp
each sale is one id in raw.sales latest by stamp { -> rate  time day  eur decimal = ENGINE\"\"\"round({amount} * {rate.rate}, 2)\"\"\" [EUR]  measure n = sum(eur) }
table mart.t = n by day""".replace("ENGINE", engine),                                                                                                                            # N07
      ("load", table("sales", id="int", currency="text", amount="dec", day="date", stamp="time") + table("rates", currency="text", day="date", rate="dec", stamp="time")
       + rows("sales", (1, "USD", 10, "2026-03-01", "2026-03-01")) + rows("rates", ("USD", "2026-03-01", 0.5, "2026-03-01"))), ("refresh", None), ("see", "select n + 0e0 from mart.t", [[5]]))
story("the newest dollar", """
source raw.sales { id int  amount decimal [USD]  day date  stamp time  arrives by stamp }
source raw.rates { currency text  day date  rate decimal [EUR/USD]  stamp time  arrives by stamp }
each rate is one currency, day in raw.rates latest by stamp
each sale is one id in raw.sales latest by stamp { -> rate('USD') as of day up to 10 days or wait  time day  measure n = sum(amount * rate.rate) }
table mart.t = n, waiting(n) as w by day""",                                                                                                                                    # N08
      ("load", table("sales", id="int", amount="dec", day="date", stamp="time") + table("rates", currency="text", day="date", rate="dec", stamp="time")
       + rows("sales", (1, 100, "2026-03-05", "2026-03-05"), (2, 100, "2026-03-25", "2026-03-25")) + rows("rates", ("USD", "2026-03-01", 0.5, "2026-03-01"), ("GBP", "2026-03-24", 9, "2026-03-24"))), ("refresh", None),
      ("see", "select day, n + 0e0, w from mart.t order by day", [["2026-03-05", 50, 0], ["2026-03-25", 0, 1]]))
story("a pair of which one half waits", """
source raw.sales { id int  a int or null means unknown  b int  day date  stamp time  arrives by stamp }
each sale is one id in raw.sales latest by stamp { time day  measure pairs = count(distinct (a, b)) }
table mart.t = pairs, waiting(pairs) as w by day""",                                                                                                                            # N09
      ("load", table("sales", id="int", a="int?", b="int", day="date", stamp="time") + rows("sales", (1, 1, 10, "2026-03-01", "2026-03-01"), (2, None, 10, "2026-03-01", "2026-03-01"), (3, None, 20, "2026-03-01", "2026-03-01"))),
      ("refresh", None), ("see", "select pairs, w from mart.t", [[1, 2]]))
story("a rule about a rate that has not come", """
source raw.rates { currency text  day date  rate decimal [EUR/currency]  stamp time  arrives by stamp }
source raw.sales { id int  currency text  amt decimal [EUR]  day date  stamp time  arrives by stamp }
each rate is one currency, day in raw.rates latest by stamp
each sale is one id in raw.sales latest by stamp { -> rate or wait  time day  v = case when rate.rate > 0 then amt else amt * 2 end  measure n = sum(v) }
table mart.t = n, waiting(n) as w, complete(n) as all_ by day""",                                                                                                                # N10
      ("load", table("rates", currency="text", day="date", rate="dec", stamp="time") + table("sales", id="int", currency="text", amt="dec", day="date", stamp="time")
       + rows("rates", ("EUR", "2026-03-01", 1, "2026-03-01")) + rows("sales", (1, "EUR", 10, "2026-03-01", "2026-03-01"), (2, "USD", 10, "2026-03-01", "2026-03-01"))), ("refresh", None),
      ("see", "select n + 0e0, w, all_ from mart.t", [[10, 1, None]]))
story("a text made of nothing", """
source raw.sales { id int  note text or null means unknown  day date  stamp time  arrives by stamp }
each sale is one id in raw.sales latest by stamp { time day  v = concat(note, '!')  measure n = count(v) }
table mart.t = n, waiting(n) as w by day""",                                                                                                                                    # N11
      ("load", table("sales", id="int", note="text?", day="date", stamp="time") + rows("sales", (1, "hi", "2026-03-01", "2026-03-01"), (2, None, "2026-03-01", "2026-03-01"))), ("refresh", None), ("see", "select n, w from mart.t", [[1, 1]]))
SHOP = """
source raw.orders { id int  amount decimal [EUR]  discount decimal [EUR] or null means 0  coupon text or '' means 'none'  day date  stamp time  arrives by stamp }
each order is one id in raw.orders latest by stamp { time day  measure revenue = sum(amount - discount) }
table mart.t = revenue by day"""
def shop_day(day, discount, coupon): return rows("orders", *[(100 * day + i, 20 + i, discount(i), coupon(i), f"2026-03-{day:02}", f"2026-03-{day:02} 20:00:00") for i in range(15)])
SHOP_DAYS = table("orders", id="int", amount="dec", discount="dec", coupon="text", day="date", stamp="time") + "".join(shop_day(d, lambda i: i % 3, lambda i: ["", "A", "B"][i % 3]) for d in range(1, 13))
story("the sale is over", SHOP, ("load", SHOP_DAYS), ("refresh", None), ("load", shop_day(13, lambda i: 0, lambda i: "")), ("refresh", None))                                      # N15
story("everybody uses one coupon", SHOP, ("load", SHOP_DAYS), ("refresh", None), ("load", shop_day(13, lambda i: i % 3, lambda i: "SPRING")), ("refresh", "note: raw.orders.coupon is the same in all new rows"))

# the side chat: days that one of the two engines cannot write down in a column of days
story("a founding day and a day that never comes", """
source raw.people { id int  born date  gone date  stamp time  arrives by stamp }
each person is one id in raw.people { measure people = count()  age = 2026-01-01 - born  forever = gone > 2150-01-01 }
table mart.t = id, born, gone, age, forever of each person""",
      ("load", table("people", id="int", born="date", gone="date", stamp="time") + rows("people", (1, "1948-02-25", "2199-12-31", "2026-01-01"), (2, "1970-01-01", "2026-01-01", "2026-01-01"))), ("refresh", None),
      ("see", "select id, born, gone, age, forever from mart.t order by id", [[1, "1948-02-25", "2199-12-31", 28435, True], [2, "1970-01-01", "2026-01-01", 20454, False]]))
story("a column that cannot hold the day", """
source raw.people { id int  gone date  stamp time  arrives by stamp }
each person is one id in raw.people { measure staying = count() where gone > 2150-01-01 }
table mart.t = staying""",
      ("load", table("people", id="int", gone="=Date", stamp="time") + rows("people", (1, "2026-01-01", "2026-01-01"))), ("stops", "raw.people.gone is a Date, which lasts from 1970-01-01 to 2149-06-06"), on=("click",))

# the replay of real repairs: a partner that is found by what another partner says
story("the account of the item of a line", """
source raw.items { id int  account_id int or null means none  stamp time  arrives by stamp }
source raw.accounts { id int  name text  sort kind in ('cost') or other  stamp time  arrives by stamp }
source raw.lines { id int  own_account int or null means none  item_id int or null means none  amount decimal [EUR]  stamp time  arrives by stamp }
each account is one id in raw.accounts latest by stamp { cost = sort = 'cost' }
each item is one id in raw.items latest by stamp
each line is one id in raw.lines latest by stamp {
  -> item(item_id) or missing
  account_id = own_account else item.account_id
  -> account(account_id) or missing
  counts when account is not null and account.cost
  measure costs = sum(amount)  measure nameless = count() where item is null
}
table mart.t = id, account_id, account.name else '?' as name, item.id is null as alone of each line
table mart.u = costs, nameless by account.name""",
      ("load", table("items", id="int", account_id="int?", stamp="time") + table("accounts", id="int", name="text", sort="text", stamp="time") + table("lines", id="int", own_account="int?", item_id="int?", amount="dec", stamp="time")
       + rows("items", (1, 10, "2026-03-01"), (2, None, "2026-03-01")) + rows("accounts", (10, "rent", "cost", "2026-03-01"), (11, "fuel", "cost", "2026-03-01"), (12, "sales", "income", "2026-03-01"))
       + rows("lines", (1, None, 1, 5, "2026-03-01"), (2, 11, 1, 7, "2026-03-01"), (3, None, 2, 9, "2026-03-01"), (4, 12, None, 3, "2026-03-01"), (5, 11, None, 2, "2026-03-01"))),
      ("refresh", None), see("id, account_id, name, alone", [[1, 10, "rent", False], [2, 11, "fuel", False], [5, 11, "fuel", True]]), ("see", "select name, costs + 0e0, nameless from mart.u order by name", [["fuel", 9, 1], ["rent", 5, 0]]),
      ("load", rows("items", (1, 11, "2026-03-02"), (2, 10, "2026-03-02")) + rows("accounts", (12, "sales", "cost", "2026-03-02"))), ("refresh", None),
      see("id, account_id, name, alone", [[1, 11, "fuel", False], [2, 11, "fuel", False], [3, 10, "rent", False], [4, 12, "sales", True], [5, 11, "fuel", True]]))

if __name__ == "__main__":
    main()
