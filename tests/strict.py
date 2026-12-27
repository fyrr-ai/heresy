"""Programs that would publish a wrong number without a word: each is refused, and by the rule that is meant. Beside each stands the right one, which must pass.

strict.py [word]
"""
import concurrent.futures as cf, os, subprocess, sys, tempfile, time
import os; os.environ["HERESY_TESTS"] = "1"     # the switches for old programs

HERESY = os.environ.get("HERESY", os.path.join(os.path.dirname(os.path.abspath(__file__)), "../target/release/sin"))

BASE = """days in 'UTC'
source raw.rates     { currency text  day date  eur_per_unit decimal [EUR/currency]  loaded_at time  arrives by loaded_at }
source raw.customers { customer_id int  name text  country kind in ('CZ', 'DE') or other  since date or null means unknown  loaded_at time  arrives by loaded_at
                       ignores country because 'orders of every country count' }
source raw.orders    { order_id int  customer_id int  channel kind in ('web', 'desk')  is_test bool  ordered_at time  currency text  amount decimal [currency]
                       discount decimal [currency] or null means 0  sent_at time or null means none  note text or '' means 'none'
                       status state in ('placed', 'paid', 'void')  updated_at time  loaded_at time  arrives by loaded_at }
source raw.lines     { order_id int  no int  kind kind in ('goods', 'post')  price decimal [EUR]  loaded_at time  arrives by loaded_at }
each rate     is one currency, day in raw.rates latest by loaded_at
each customer is one customer_id in raw.customers latest by loaded_at
each line     is one order_id, no in raw.lines latest by loaded_at, part of order
each order is one order_id in raw.orders latest by updated_at {
  -> customer
  -> rate as of day up to 3 days or wait
  time day = day(ordered_at)
  counts when status in ('placed', 'paid') not ('void')
  counts when not is_test
  net     = (amount - discount) * rate.eur_per_unit
  goods   = sum(line.price) where line.kind = 'goods'
  label   = case status when 'placed' then 'open' when 'paid' then 'closed' when 'void' then 'gone' end
  require amount >= 0 'an order below zero'
  measure orders  = count()
  measure revenue = sum(net)
}
table mart.daily = orders, revenue, waiting(revenue) as waiting by day, channel
"""
COUNTS = "counts when status in ('placed', 'paid') not ('void')"
MEASURE = "  measure orders  = count()\n"
IGNORES = "\n                       ignores country because 'orders of every country count'"
TEST = "  counts when not is_test\n"
TOTAL = ("sent_at time", "sent_at time or null means none  total decimal [EUR]", MEASURE + "  measure billed = sum(total)\n")
def text(sql, why, *wanted): return ("days in", f"each stop is one id from duck\"\"\"{sql}\"\"\" {{ id int }} because '{why}' {{ measure stops = count() }}\ndays in", *wanted)
# what stands there, what is written instead, the rule that refuses it and words of the message; None: it is right
CASES = [
    # the first words of somebody who comes from SQL: no rule, but the right word
    ("is_test bool", "is_test boolean", "", "`boolean` is called `bool` here"),
    ("name text", "name varchar", "", "`varchar` is called `text` here"),
    ("amount decimal [currency]\n", "amount decimal(18, 2) [currency]\n", "", "`decimal` has no size"),
    ("day date  eur_per_unit", "day date not null  eur_per_unit", "", "a value is always there, unless the column says `or null`"),
    ("since date or null means unknown", "since date null", "", "may it be missing?"),
    ("price decimal [EUR]", "price decimal EUR", "", "is `EUR` a unit?"),
    ("price decimal [EUR]", "price decimal [EUR]  VAT text", None, ""),
    ("status state in (", "status in (", "", "what is `status`?"),
    ("status state in (", "status text state in (", "", "`state in` stands in the place of the type"),
    ("kind kind in ('goods', 'post')", "kind kind ('goods', 'post')", "", "which values can `kind` have?"),
    # what a missing value means
    ("or null means 0", "or null", "missing", "what does it mean that `discount` is missing"),
    ("or '' means 'none'", "or ''", "missing", "what does it mean that `note` is missing"),
    ("or null means 0", "or null means unknown", None, ""),
    ("or null means 0", "or null means none", "missing", "`discount` may be missing here"),
    ("or null means 0", "or null means 'x'", "missing", "is no decimal"),
    (MEASURE, MEASURE + "  measure late = count() where sent_at > ordered_at\n", "missing", "`sent_at` may be missing here"),
    (MEASURE, MEASURE + "  measure late = count() where sent_at is not null and sent_at > ordered_at\n", None, ""),
    (MEASURE, MEASURE + "  measure open = count() where sent_at is null or sent_at > now\n", None, ""),
    (MEASURE, MEASURE + "  measure last_sent = max(sent_at)\n", "missing", "rows without `sent_at` are not in this"),
    (MEASURE, MEASURE + "  measure last_sent = max(sent_at) where sent_at is not null\n", None, ""),
    ("by day, channel", "by day(sent_at)", "missing", "`sent_at` may be missing here"),
    # one part is missing, and the whole is gone
    ("customer\n", "customer or missing\n  who = customer.name || channel\n", "missing", "where `customer` is missing, all of this is, although `channel` is there"),
    ("customer\n", "customer or missing\n  who = (customer.name else '') || channel\n", None, ""),
    ("customer\n", "customer or missing\n  who = 'to ' || customer.name\n", None, ""),
    ("or null means 0", "or null means none", "missing", "where `discount` is missing, all of this is, although `amount` is there"),
    ("(amount - discount)", "case when discount is not null then amount - discount else amount end", None, ""),
    (MEASURE, "  late = sent_at > ordered_at\n" + MEASURE, "missing", "where `sent_at` is missing, this is neither true nor false"),
    (MEASURE, "  late = sent_at is not null and sent_at > ordered_at\n" + MEASURE, None, ""),
    (MEASURE, "  took = hours(sent_at - ordered_at)\n" + MEASURE, None, ""),
    # a gap does not end where somebody writes null
    (MEASURE, "  took = case when sent_at is null then null else hours(sent_at - ordered_at) end\n" + MEASURE + "  measure typical = avg(took)\n", "missing", "`sent_at` may be missing here"),
    (MEASURE, "  took = case when sent_at is not null then hours(sent_at - ordered_at) end\n" + MEASURE + "  measure typical = avg(took)\n", "missing", "`sent_at` may be missing here"),
    (MEASURE, "  took = case when sent_at is not null then hours(sent_at - ordered_at) end\n" + MEASURE + "  measure typical = avg(took) where sent_at is not null\n", None, ""),
    ("rate.eur_per_unit\n", "case when rate.eur_per_unit is not null then rate.eur_per_unit end\n", None, ""),
    (", waiting(revenue) as waiting", "", "gap", "leaves out the rows that wait for their `rate`"),
    # what has one possible value was meant to be something else
    (MEASURE, "  part = goods / goods\n" + MEASURE, "always", "this is always 1"),
    (MEASURE, MEASURE + "  measure gross = sum(net)\n  measure share = revenue / gross\n", "always", "`revenue` and `gross` are the same"),
    (MEASURE, "  parts = count(line)\n" + MEASURE + "  measure empty = count() where parts < 0\n", "always", "this is never true: `parts` is 0 or more"),
    (MEASURE, "  parts = count(line)\n" + MEASURE + "  measure empty = count() where parts = 0\n", None, ""),
    ("require amount >= 0", "require count(line) >= 0", "always", "this is always true"),
    (MEASURE, "  paid_amount = null\n" + MEASURE, "always", "`paid_amount` is always empty"),
    ("by day, channel\n", "by day, channel\ntable mart.rows = order_id, null as paid_on of each order\n", "always", "`paid_on` is always empty"),
    (MEASURE, MEASURE + "  measure nobody = count() where customer_id = null\n", "always", "nothing is equal to null"),
    (MEASURE, "  first_day = min(day) per order_id\n" + MEASURE, "always", "every group has one row"),
    (MEASURE, "  first_day = min(day) per day\n" + MEASURE, "always", "all rows of a group have the same `day`"),
    (MEASURE, "  first_day = min(day) per customer_id\n" + MEASURE, None, ""),
    (MEASURE, "  size = case when amount > 100 then 'big' when amount > 10 then 'big' else 'big' end\n" + MEASURE, "always", "every branch gives `'big'`"),
    (MEASURE, MEASURE + "  measure real = count() where not is_test and not is_test\n", "always", "is asked twice"),
    # a foreign thing under a known name
    ("by day, channel\n", "by day, channel\ntable mart.rows = order_id, channel as status of each order\n", "one-definition", "every `order` has a `status` of its own"),
    ("by day, channel\n", "by day, channel\ntable mart.rows = order_id, amount - discount as amount, customer.name as buyer of each order\n", None, ""),
    ("by day, channel\n", "by day, customer.country as channel\n", "one-definition", "every `order` has a `channel` of its own"),
    # numbers that nobody has measured
    ("* rate.eur_per_unit", "* (rate.eur_per_unit else 1)", "made-up", "nobody has measured this 1"),
    ("* rate.eur_per_unit", "* (rate.eur_per_unit else 0)", "made-up", "nobody has measured this 0"),
    ("* rate.eur_per_unit", "* case when rate.eur_per_unit is null then 1 else rate.eur_per_unit end", "made-up", "nobody has measured this 1"),
    ("* rate.eur_per_unit", "* case when rate.eur_per_unit is not null then rate.eur_per_unit else 1 end", "made-up", "nobody has measured this 1"),
    ("customer\n", "customer or missing\n  since = customer.since else 2020-01-01\n", "made-up", "nobody has measured this 2020-01-01"),
    (("customer\n", IGNORES), ("customer or missing\n  country = customer.country else 'nobody'\n", ""), None, ""),
    # states and kinds
    ("status state in", "status text in", "state", "is `status` a state or a kind"),
    (COUNTS, "", "state", "which `order` count"),
    (COUNTS, "counts when status != 'void'", "state", "this counts 'placed', 'paid' without saying so"),
    (COUNTS, "counts when status not in ('void')", "state", "this counts 'placed', 'paid' without saying so"),
    (COUNTS, "counts when status in ('placed', 'paid')", "state", "and 'void'?"),
    (COUNTS, "counts when status = 'paid'", "state", "and 'placed', 'void'?"),
    (COUNTS, "counts when status in ('placed', 'paid', 'void')", None, ""),
    (COUNTS, COUNTS.replace("'void'", "'voided'"), "closed-list", "'voided' is not one of the values"),
    (COUNTS, COUNTS.replace("('void')", "('void', 'paid')"), "closed-list", "'paid' stands on both sides"),
    ("('placed', 'paid', 'void')  updated", "('placed', 'paid', 'void', 'held')  updated", "state", "and 'held'?"),
    (MEASURE, MEASURE + "  measure paid = count() where status = 'paid'\n", "state", "and 'placed', 'void'?"),
    (MEASURE, MEASURE + "  measure paid = count() where status in ('paid') not ('placed', 'void')\n", None, ""),
    ("when 'void' then 'gone' end", "else 'gone' end", "state", "and 'void'?"),
    ("when 'void' then 'gone' end", "when 'void' then 'gone' else 'new' end", "state", "`else` waits for the next one"),
    ("status state in ('placed', 'paid', 'void')", "status state in ('placed', 'paid', 'void') or other", "state", "a state has no `or other`"),
    ("country kind in ('CZ', 'DE') or other", "country text", None, ""),
    ((MEASURE, IGNORES), (MEASURE + "  measure czech = count() where customer.country = 'CZ'\n", ""), None, ""),
    (("country kind in ('CZ', 'DE') or other", MEASURE), ("country text", MEASURE + "  measure czech = count() where customer.country = 'CZ'\n"), "closed-list", "`customer.country` is any text"),
    (MEASURE, MEASURE + "  measure czech = count() where customer.country = 'Cz'\n", "closed-list", "'Cz' is not one of the values"),
    # rows that nobody sees go away
    ("latest by updated_at {", "latest by updated_at where amount >= 0 {", "where", "are gone here before anything looks at them"),
    ("latest by updated_at {", "latest by updated_at where status = 'paid' {", "where", "are gone here before anything looks at them"),
    ("latest by updated_at {", "latest by updated_at where not is_test {", None, ""),
    ("latest by updated_at {", "latest by updated_at where channel = 'web' and customer_id is not null {", "state", "and 'desk'? This rule about `channel` does not say"),
    ("latest by updated_at {", "latest by updated_at where channel in ('web') not ('desk') and customer_id is not null {", None, ""),
    ("up to 3 days or wait", "up to 3 days or skip", "missing", "would be gone, and nobody would see it"),
    # old rates
    ("as of day up to 3 days or wait", "as of day or wait", "as-of", "how old may a `rate` be"),
    ("as of day up to 3 days or wait", "as of day however old or wait", None, ""),
    ("as of day up to 3 days or wait", "or wait up to 10 days", None, ""),
    # what nobody speaks of
    (IGNORES, "", "unused", "nothing asks for `country`"),
    (IGNORES, "\n ignores country", "why", "why does `country` not matter"),
    (IGNORES, IGNORES + "  ignores name", None, ""),
    (IGNORES, IGNORES + "  ignores _loaded_by, row_hash", None, ""),
    (IGNORES, IGNORES + "  ignores _deleted", "why", "why does `_deleted` not matter"),
    (IGNORES, IGNORES + "  ignores _deleted, isClosed because 'the shop never deletes a customer and never closes one'", None, ""),
    (IGNORES, IGNORES + "  ignores _deleted, isClosed because 'the shop never deletes a customer'", "why", "why does `isClosed` not matter? The reason does not speak of it"),
    (IGNORES, IGNORES + "  ignores _deleted, isClosed because 'only the name is shown'", "why", "why do `_deleted`, `isClosed` not matter? The reason does not speak of them"),
    (TEST, "", "unused", "nothing asks for `is_test`"),
    ("currency text  amount", "currency text  cancelled_at time or null means none  amount", "unused", "nothing asks for `cancelled_at`"),
    ("currency text  amount", "currency text  accountType text  amount", "unused", "nothing asks for `accountType`"),
    ("currency text  amount", "currency text  shipped_to text  amount", None, ""),
    ("currency text  amount", "currency text  ignores channel  amount", "unused", "`channel` is ignored here, and something asks for it"),
    # what somebody chose
    (MEASURE, MEASURE + "  measure big = count() where amount > 100\n", "why", "why 100?"),
    (MEASURE, MEASURE + "  measure big = count() where amount > 100 because 'sales looks after these by hand'\n", None, ""),
    (MEASURE, MEASURE + "  measure big = count() where amount > 100 because 'big'\n", "why", "`because 'big'` does not say it"),
    (MEASURE, MEASURE + "  measure free = count() where amount = 0\n", None, ""),
    (MEASURE, "  took = hours(sent_at - ordered_at) / 24\n" + MEASURE, None, ""),
    (MEASURE, "  vat = net * 0.21\n" + MEASURE, "why", "why 0.21?"),
    (MEASURE, "  size = case when discount > 5 then 'much' else 'little' end\n" + MEASURE, "why", "why 5?"),
    (MEASURE, "  handled = sent_at else updated_at\n" + MEASURE, "why", "why does `sent_at` come before `updated_at`?"),
    (MEASURE, "  handled = sent_at else updated_at because 'the parcel says more than the form'\n" + MEASURE, None, ""),
    (MEASURE, "  handled = sent_at else '2020-01-01'\n" + MEASURE, None, ""),
    (TEST, TEST + "  counts when amount > 0\n", "why", "why does one `order` count and another one not?"),
    (TEST, TEST + "  counts when amount > 0 because 'a free order is a gift'\n", None, ""),
    (MEASURE, MEASURE + "  measure late = count() where note like '%late%'\n", "why", "why '%late%'?"),
    (MEASURE, MEASURE + "  measure weekend = count() where weekday(day) >= 6\n", None, ""),
    ("by day, channel\n", "by day, channel\ntable mart.big = order_id of each order where amount > 500\n", "why", "why 500?"),
    ("by day, channel\n", "by day, channel\ntable mart.big = order_id of each order where amount > 500 because 'the bank asks about these'\n", None, ""),
    # sorts that somebody has listed
    (TEST, TEST + "  counts when channel = 'web'\n", "state", "and 'desk'? This rule about `channel` does not say"),
    (TEST, TEST + "  counts when channel in ('web') not ('desk')\n", None, ""),
    ((TEST, IGNORES), (TEST + "  counts when customer.country in ('CZ') not ('DE')\n", ""), "state", "and what nobody has listed?"),
    ((TEST, IGNORES), (TEST + "  counts when customer.country in ('CZ', other) not ('DE')\n", ""), None, ""),
    ((TEST, IGNORES), (TEST + "  counts when customer.country in ('CZ') not ('DE', other)\n", ""), None, ""),
    ((TEST, IGNORES), (TEST + "  counts when customer.country in ('CZ', other)\n", ""), "closed-list", "other"),
    # two names for one thing
    (MEASURE, MEASURE + "  measure gross = sum(net)\n", "one-definition", "says the same as"),
    (MEASURE, MEASURE + "  measure gross = revenue\n", None, ""),
    (MEASURE, "  gross = (amount - discount) * rate.eur_per_unit\n" + MEASURE, "one-definition", "says the same as"),
    ("orders, revenue, waiting", "orders, revenue, revenue as gross, waiting", "one-definition", "shows the same as"),
    # a whole and its parts
    (("sent_at time", MEASURE), ("total decimal [EUR]  sent_at time", MEASURE + "  measure billed = sum(total)\n"), "whole", "do they add up to it?"),
    (("sent_at time", MEASURE), ("total decimal [EUR]  sent_at time", "  require total = goods 'the lines add up'\n" + MEASURE + "  measure billed = sum(total)\n"), None, ""),
    (("sent_at time", MEASURE, "part of order\n"), ("total decimal [EUR]  sent_at time", MEASURE + "  measure billed = sum(total)\n", "part of order because 'the total has the post in it'\n"), None, ""),
    # over no rows there is no largest one
    (MEASURE, "  dearest = max(line.price)\n" + MEASURE + "  measure odd = count() where dearest > goods\n", "missing", "where there is no `line`, this is neither true nor false"),
    (MEASURE, "  dearest = max(line.price)\n" + MEASURE + "  measure odd = count() where dearest is not null and dearest > goods\n", None, ""),
    (MEASURE, "  dearest = max(line.price)\n" + MEASURE + "  measure odd = count() where count(line) > 0 and dearest > goods\n", None, ""),
    (MEASURE, "  rest = goods - max(line.price)\n" + MEASURE, "missing", "where there is no `line`, all of this is missing, although `goods` is there"),
    (MEASURE, "  back = day > previous(day) per customer_id by ordered_at\n" + MEASURE, "missing", "where there is no `previous order`"),
    # what nobody can see behind a text of SQL
    ("days in", "each stop is one stop_id from duck\"\"\"select stop_id from raw.stops where not closed\"\"\" { stop_id int } because 'a closed stop has no shop' { measure stops = count() }\ndays in", "text", "reads `raw.stops`, and nothing describes it"),
    ("days in", "each stop is one id from duck\"\"\"select order_id as id from raw.lines\"\"\" { id int } { measure stops = count() }\ndays in", "why", "nobody can look into the text behind `stop`"),
    ("days in", "each stop is one id from duck\"\"\"select distinct order_id as id from raw.lines\"\"\" { id int } because 'an order without lines has no stop' { measure stops = count() }\ndays in", None, ""),
    # what can be seen inside of it
    text("select order_id as id from raw.lines l where l.kind = 'goods'", 'only goods have a stop, the post has none', None, ""),
    # another value that somebody has listed: what is it to this text?
    text("select order_id as id from raw.lines l where l.kind = 'goods'", 'only goods have a stop', "state", "asks whether `kind` is 'goods'. And 'post'? It does not say"),
    text("select order_id as id from raw.lines l where l.kind <> 'post'", 'whatever is carried has a stop', "state", "And 'goods'?"),
    text("select order_id as id from raw.lines l where l.kind = 'goods' -- 'post' is no thing", 'only things have a stop', None, ""),
    # spoken of once is enough
    text("select coalesce(o.customer_id, o.order_id) as id -- the customer says it better\nfrom raw.orders o group by coalesce(o.customer_id, o.order_id)", 'whoever has bought something', None, ""),
    text("select order_id as id from raw.lines l where l.kind in ('goods', 'gifts')", 'only goods have a stop', "closed-list", "asks whether `kind` is 'gifts', and that is not one of its values"),
    text("select order_id as id from raw.lines l where l.weight > 0", 'only what weighs something has a stop', "text", "asks for `l.weight`, and `source raw.lines` does not describe it"),
    text("select customer_id as id from raw.customers c where trim(lower(c.name)) not in ('test')", 'testers have no stop', "state", "asks whether `name` is 'test', and nobody has listed what else it can be"),
    text("select customer_id as id from raw.customers where case name when 'test' then false else true end", 'testers have no stop', "state", "asks whether `name` is 'test'"),
    text("select customer_id as id from raw.customers c where c.country = 'cz'", 'the others are abroad', "unused", "`country` is ignored here, and something asks for it"),
    (("days in", IGNORES), (text("select customer_id as id from raw.customers c where c.region = 'west'", 'the others are abroad')[1], IGNORES + " ignores region because 'the region does not matter'"), "unused", "`region` is ignored here, and the text behind `stop` asks for it"),
    text("select order_id as id from raw.orders where amount > 40 and note <> ''", 'small ones have no stop', "why", "decides something that no sentence speaks of"),
    text("select order_id as id from raw.orders where amount > 40 and note <> ''", 'orders up to 40 crowns have no stop', None, ""),
    text("select order_id as id from raw.orders\n  -- below that nobody drives there\n  where amount > 40", 'small ones have no stop', None, ""),
    text("select order_id as id from raw.orders where amount > 40 -- nobody drives there below that", 'small ones have no stop', None, ""),
    text("select order_id as id from raw.orders where ordered_at > now() - interval '72 hours'", 'old ones have no stop', "why", "decides something that no sentence speaks of"),
    text("select order_id as id from raw.orders where ordered_at > timestamp '2026-01-15 00:00:00'", 'there were no stops before 2026-01-15', None, ""),
    text("select coalesce(customer_id, order_id) as id from raw.orders", 'one stop for a customer', None, ""),
    text("select coalesce(order_id, customer_id) as id from raw.orders", 'one stop for a customer', "why", "decides something that no sentence speaks of"),
    text("select order_id as id from raw.orders where round(amount, 2) * 100 > 0 and coalesce(note, '') <> '' limit 1", 'one of them will do', None, ""),
    # what is no question: rows of a function, a query inside of a query, a word that only looks like a column
    text("select o.order_id as id from raw.orders o, unnest([1, 2]) as u(weight) where u.weight = 1 and exists (select 1 from raw.lines l where l.order_id = o.order_id)", 'orders with lines have a stop', None, ""),
    text("with big as (select order_id, sum(price) as total from raw.lines group by order_id) select b.order_id as id from big b where b.total > 0", 'free ones have no stop', None, ""),
]


def ask(change):
    old, new, *_ = change
    text = BASE
    for a, b in [(old, new)] if isinstance(old, str) else zip(old, new):
        assert text.count(a) == 1, a
        text = text.replace(a, b)
    with tempfile.TemporaryDirectory() as d:
        open(f"{d}/p.each", "w").write(text)
        r = subprocess.run([HERESY, "check", f"{d}/p.each"], capture_output=True, text=True)
        return r.returncode, (r.stdout + r.stderr).strip()


def main():
    word, start, bad = sys.argv[1] if len(sys.argv) > 1 else "", time.time(), 0
    todo = [("days in", "days in", None, "")] + [c for c in CASES if word in f"{c[0]} {c[1]}"]
    with cf.ThreadPoolExecutor(8) as ex:
        for c, (code, said) in zip(todo, ex.map(ask, todo)):
            ok = code == 0 if c[2] is None else any(l.startswith(f"error[{c[2]}]" if c[2] else "error: ") and c[3] in l for l in said.split("\n"))
            bad += not ok
            if not ok or word:
                print(f"{'ok  ' if ok else 'FAIL'} `{c[0]}` -> `{c[1]}`: wanted {c[2]} `{c[3]}`\n     " + said[:900].replace("\n", "\n     "))
    print(f"{len(todo) - bad} of {len(todo)} programs judged right ({sum(c[2] is None for c in todo)} of them must pass), {time.time() - start:.0f} s")
    sys.exit(bad > 0)


main()
