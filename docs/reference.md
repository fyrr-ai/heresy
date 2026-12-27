# Heresy: language reference

This describes what the compiler does today. The word behind each code block says how it is tried: `base` is the shop that the others stand on, `with` is added to it, `in order` is written into that `each`, `alone` is a program of its own,
and `refused RULE` must be refused by that rule. `tests/reference.py` runs them all. A message prints its rule in front, as in `error[repeated]`, so that you can look it up here. The page to learn the language from is [guide.md](guide.md).

1. [A program](#1-a-program) · 2. [Sources](#2-sources) · 3. [What one row is](#3-what-one-row-is) · 4. [Links](#4-links) · 5. [Values](#5-values) · 6. [What counts](#6-what-counts) ·
7. [Numbers](#7-numbers) · 8. [Questions](#8-questions) · 9. [What must hold](#9-what-must-hold) · 10. [Days and moments](#10-days-and-moments) · 11. [Units](#11-units) · 12. [Functions](#12-functions) ·
13. [The engine's own words](#13-the-engines-own-words) · 14. [Reasons and contracts](#14-reasons-and-contracts) · 15. [Is this change right?](#15-is-this-change-right) · 16. [Out into the database](#16-out-into-the-database) ·
17. [Rules](#17-rules) · 18. [Grammar](#18-grammar) · 19. [Not there yet](#19-not-there-yet)

## 1. A program

All `*.each` files that are given to a command are one program. Their order, and the order of definitions, means nothing. A name has one meaning in the whole program. `--` starts a comment, `/* */` encloses one.
Text stands in single quotes, a day is written `2026-11-01`. A name that is no plain word stands in double quotes.

A program has four kinds of sentences: what others write (`source`), what one row is (`each`), what a number means (`measure`), and what somebody wants to see (`table`, `panel`, `alert`, `export`).
Joins, `group by`, incremental filters, tests and lineage have no notation. They follow from the four.

The examples below use this shop.

```sql base
days in 'Europe/Prague'

source raw.orders {
  order_id     int
  customer_id  int
  ordered_at   time
  currency     text
  amount       decimal [currency]
  discount     decimal [currency] or null means 0
  status       state in ('placed', 'paid', 'void')
  channel      kind in ('web', 'desk') or other
  sent_at      time or null means none
  updated_at   time
  loaded_at    time
  arrives by loaded_at
}
source raw.lines     { order_id int  line_no int  product_id int  quantity int [piece]  unit_cost decimal [EUR/piece]  loaded_at time  key order_id, line_no  arrives by loaded_at }
source raw.rates     { currency text  day date  eur_per_unit decimal [EUR/currency]  loaded_at time  arrives by loaded_at }
source raw.customers { customer_id int  country kind in ('CZ', 'DE') or other  since_day date  updated_at time  loaded_at time  arrives by loaded_at }
source raw.products  { product_id int  category text  loaded_at time  arrives by loaded_at }
source raw.payments  { payment_id int  order_id int  paid_on date  amount decimal [EUR]  loaded_at time  arrives by loaded_at }

each rate     is one currency, day in raw.rates latest by loaded_at
each customer is one customer_id in raw.customers latest by updated_at
each product  is one product_id in raw.products latest by loaded_at

each order is one order_id in raw.orders latest by updated_at {
  -> customer or missing
  -> rate or wait
  time day = day(ordered_at)
  counts when status in ('placed', 'paid') not ('void')

  country = customer.country else 'unknown'
  money   = (amount - discount) * rate.eur_per_unit

  measure orders       = count()
  measure web_orders   = count() where channel in ('web') not ('desk', other)
  measure revenue      = sum(money)
  measure known_orders = count() where money is not null
}

each line is one order_id, line_no in raw.lines, part of order {
  -> product or missing
  category = product.category else 'unknown'
  cost     = quantity * unit_cost
  measure cost = sum(cost) where order.money is not null
}

each payment is one payment_id in raw.payments latest by loaded_at {
  -> order(order_id) or missing
  time paid_on
  measure paid = sum(amount)
}

measure margin = (revenue - cost) / revenue

table mart.daily_sales = orders, revenue, waiting(revenue) as waiting by day, country
```

## 2. Sources

A source is a table that somebody else writes, and its name says in which schema it is. Its description is a list of promises. The compiler relies on them, and every load is asked whether it keeps them.

```sql alone
source raw.rentals {
  rental_id   int
  currency    text
  fee         decimal [currency]                            -- its unit is in another column
  deposit     decimal [EUR] or null means 0                 -- may be missing, and is read as 0 then
  tax         decimal [EUR] or null means unknown           -- may be missing, and has to come: numbers wait for it
  returned_at time or null means none                       -- may be missing: there is no such thing (yet)
  coupon      text or '' means 'no coupon'                  -- the same for an empty text
  status      state in ('open', 'back', 'lost')             -- what one row goes through: a closed list
  kind        kind in ('bike', 'boat') or other             -- sorts of things: `or other` leaves the list open
  loaded_at   time
  key rental_id                                             -- what one row is, if no `each` says it
  arrives by loaded_at                                      -- how new rows are found; it only grows
  ignores clerk_note                                        -- a column that the program does not need
  ignores is_gift because 'a gift voucher is paid like any other rental'
}
```

**Types** are `int`, `decimal`, `float`, `text`, `bool`, `date` (a day), `time` (a moment, kept in UTC), and those of the engine: `click.Array(String)`. `at day` marks a level, for example a stock on that day: `on_hand int [piece] at day`.

**A value that may be missing** says what that means, because a missing value is where wrong numbers begin. Without `or null` a value is promised, and a load that breaks the promise stops.

| Written | A row without the value |
| --- | --- |
| `or null means 0`, `means 'none'`, `means 2000-01-01` | is read as if this stood there. Nobody can check that: it goes on the list of what is [taken on trust](#14-reasons-and-contracts) |
| `or null means unknown` | waits: it is in no number that needs the value, and `waiting(...)` counts it |
| `or null means none` | has no such thing. Whoever uses the value asks for it first: `is not null` |

A text that may be missing in both ways says both: `or null or '' means 'none'`. What is promised to be there is really there: NULL in a column that says only `or ''`, or an empty text in one that says only `or null`, stops the load.

**States and kinds.** A `state` is what a row goes through. Its list is closed: a new value stops the load, and every rule about it has to place all of its values ([section 6](#6-what-counts)). A `kind` is a sort of things; with `or other` new
values may come: one that nobody has listed is told, and nothing stops. Only [the first load](#16-out-into-the-database) asks you to list what is there already. A plain `text` cannot be compared with a written word, because nobody would notice another spelling `[closed-list]`.

**Columns that nobody asks for.** `is_test`, `deleted_at`, `account_type`: such a column says that some rows are not like the others. If a program describes it and does not use it, that is refused `[unused]`: either it decides what counts, or `ignores is_test because '...'`
says why it does not matter. A column that the program does not even name cannot be seen here; it is asked for [when the source is read for the first time](#16-out-into-the-database).

**A name that is used directly is a column of the source.** A link and a column may share a name; the plain name is the column then, and `kind.title` goes through the link. A column may be called almost anything, also `version`, `value` or `order`.
Only `in`, `or`, `not`, `null`, `case`, `true` and `false` are words of the language everywhere, and names that end in `__` belong to the compiler. Two names that differ only in upper and lower case are refused: DuckDB takes them for one.

```sql refused state alone
source raw.rentals { rental_id int  status state in ('open', 'back') or other  loaded_at time  arrives by loaded_at }
```

```sql refused missing alone
source raw.rentals { rental_id int  deposit decimal [EUR] or null  loaded_at time  arrives by loaded_at }
each rental is one rental_id in raw.rentals latest by loaded_at { measure deposits = sum(deposit) }
table mart.deposits = deposits
```

```sql refused closed-list in order
  crowns = currency = 'CZK'
```

```sql refused unused alone
source raw.rentals { rental_id int  fee decimal [EUR]  is_test bool  loaded_at time  arrives by loaded_at }
each rental is one rental_id in raw.rentals latest by loaded_at { measure fees = sum(fee) }
table mart.fees = fees
```

## 3. What one row is

`each NAME is one KEY in SOURCE` says that there is one row for each key.

- `latest by COLUMN` picks the valid version when a source keeps several. Two different rows that both claim to be the latest stop the load.
- Without `latest by` the key must be unique in the source; a second row stops the load.
- `part of WHOLE` makes rows the parts of another one: they have its day, and they count when it counts.
- `one (A, B) where CONDITION` makes one row for each pair, `one (A, day) where day between FIRST and LAST` one row for each day of a span. The row has both keys: a name that both of them have must be one value, `where A.shop = B.shop` says so.
- `from click"""..."""` takes the rows of [a query of the engine](#13-the-engines-own-words).
- `where CONDITION` behind the source leaves rows out for good, before anything looks at them. So it may only ask kinds, `bool` columns, days, and whether something is there `[where]`; everything else belongs into `counts when`.

```sql with
each customer_day is one (customer, day) where customer.country = 'CZ' and day between customer.since_day and day(now) {
  measure customer_days = count()
}
each web_order is one order_id in raw.orders latest by updated_at where channel in ('web') not ('desk', other)
```

```sql refused where with
each real_order is one order_id in raw.orders latest by updated_at where amount > 0
```

## 4. Links

`-> other` leads to one row of another thing, found by its key. It says what happens when that row is not there.

| Written | Without a partner |
| --- | --- |
| `-> customer or missing` | the row counts. A value of the partner is missing, and wherever it decides something (a sum, a condition, a group) `else` or `is null` must say what then `[missing]`. `customer is null` asks whether there is a partner at all |
| `-> rate or wait` | the row waits: it is in no number that needs the partner, `waiting(...)` counts it, and it counts as soon as the partner arrives. After 3 days a load says so; `or wait up to 10 days` says how long is normal |
| `-> customer` | cannot be: such a row stops the load |

The partner is found by the names of its key, or by what stands in parentheses: `buyer -> customer(buyer_id) or missing`. A link must give the whole key `[one-partner]`, so it can never multiply rows. It finds its partner whether that one
counts or not: a payment of an order that is void still knows its order.

Two things that both call their own number `id` do not share it. `-> order` between them is refused `[one-partner]`; `-> order(order_id)` or `-> order(id)` says which one is meant. The same is asked wherever a row has both, an `id` and an `order_id`.

`as of` finds the newest partner that is not later than a day or a moment, and says how old it may be. An older one is not there. The last part of the partner's key is that day.

```sql in order
  last_rate -> rate as of day up to 3 days or wait
  any_rate  -> rate('USD') as of day(updated_at) however old or wait
  usd = amount * last_rate.eur_per_unit / any_rate.eur_per_unit
```

```sql refused one-partner
each payer is one customer_id, country in raw.customers latest by updated_at
each bill is one order_id in raw.orders latest by updated_at { -> payer(customer_id) or missing }
```

```sql refused as-of in order
  last_rate -> rate as of day or wait
  euros = amount * last_rate.eur_per_unit
```

## 5. Values

`name = expression` is a value of one row. Expressions are those of SQL: `+ - * / % ||`, comparisons, `and or not`, `between`, `in (...)`, `like`, `is null`, `case when`. A name that starts with `_` is a step on the way and is left out of `*`.

- **`a else b`** says what stands for a missing `a`. The word after `else` must not be one that the source uses itself; a load tells when it does. A number that nobody has measured is refused `[made-up]`: `rate else 1` would
  turn dollars into euros. Only `else 0` may stand for what adds up and comes from a partner that is not there. If `b` is another value of the row, somebody has chosen which of them comes first, and [says why](#14-reasons-and-contracts).
- **Texts go by their bytes** wherever they are compared, sorted, or the smallest one is taken: `B` comes before `a`. In `like`, `%` is any text and `_` one letter; `\%`, `\_` and `\\` are the signs themselves, and a backslash before any other sign is refused.
- **What is not known decides nothing.** Where a part is missing, the whole is missing. If the other part is there, that would go unnoticed, so it is refused `[missing]`: `amount - discount`, `customer.name || city`, `sent_at > ordered_at` ask first
  or say `else`. A gap does not end where somebody writes `null`, and a `case when` whose condition cannot be answered gives nothing, not the `else`.
- **Certain:** behind `x is not null and`, `x is null or`, `case when x is null then`, `count(line) > 0 and`, `where x is not null` and `counts when x is not null` the value is there and needs no `else`.
- **From a partner:** `customer.country`; several steps are possible, `line.order.customer.country`.
- **From the many rows of another thing:** `sum(line.cost)`, `count(line)`, also `min`, `max`, `avg`, each with `where`. Over no rows a sum and a count are 0, but there is no largest one: `max(payment.paid_on)` is missing for an order that nobody has paid, and `previous(day)`
  for the first one `[missing]`. A row has the sum of its own parts whether it counts or not. If a part waits, the whole waits.
- **Among siblings that share something:** `min(day) per customer_id`, `sum(money) per (customer_id, day)`; `next(x) per k by t`, `previous`, `first`, `last`, `rank`, `row`. Only rows that count are siblings. Where two are equal, the key decides. Siblings without a name are not one group `[missing]`.
- **A share of the whole:** `order.money split by quantity`. The shares add up to the amount; without any weight they are equal.
- **Dated values:** `since 2026-11-01 [until 2027-02-01] [by CLOCK] name = ...` replaces the value for the rows of those days. The clock is the day of the row, unless another one is named. The lines stand in the order of their first days; where two hold, the lower one wins.
- **What can have one value only** was meant to be something else, and is refused `[always]`: `x / x`, `x = x`, `x = null`, `count(line) < 0`, `min(day) per day`, a `case` whose branches all say the same.

```sql in order
  is_first  = day = min(day) per customer_id
  items     = sum(line.quantity)
  next_day  = next(day) per customer_id by ordered_at
  slow      = sent_at is not null and hours(sent_at - ordered_at) > 24 because 'the shop promises a day'
  since 2026-11-01 until 2027-02-01 money = (amount - discount) * rate.eur_per_unit * 0.9 because 'the partner keeps a tenth in winter'
  measure new_customers = count(distinct customer_id) where is_first
```

```sql in line
  share = order.money split by quantity
  measure revenue_of_lines = sum(share)
```

```sql refused missing in order
  measure czech = count() where customer.country = 'CZ'
```

```sql refused made-up in order
  euros = amount * (rate.eur_per_unit else 1)
```

```sql refused one-definition in order
  country = 'IT'
```

```sql refused missing in order
  measure late = count() where sent_at > ordered_at
```

```sql refused missing in order
  paid_late = max(payment.paid_on) > day
```

```sql refused always in order
  is_first = day = min(day) per (customer_id, day)
```

## 6. What counts

`counts when CONDITION` decides whether a row is in any number of its thing, or of its parts. Several lines add up: all of them must hold. A line may be dated, by the day of the row or by another clock; it ends only on the day that it names itself.

A rule about a `state` places **every** value, on the side that counts or on the other one. `=`, `!=`, `not in` and `else` are refused, because they say nothing about the values that are not named `[state]`.
A thing with a state needs such a rule; if all of them count, it says that: `counts when status in ('placed', 'paid', 'void')`.

A rule about a `kind` places every value that somebody has listed, because the ones beside `'Expense'` often mean the same: `account in ('Expense', 'Cost of Goods Sold') not ('Income', other)`. The word `other` stands for all that nobody has listed.
A single number may ask for one kind only: `count() where channel = 'web'`.

```sql in order
  since 2026-11-01 counts when status in ('paid') not ('placed', 'void') because 'from then on nobody ships before the money is there'
  since 2026-12-01 until 2027-03-01 by updated_at counts when amount > 1 because 'the test payments of the new gateway are one euro'
  label = case status when 'placed' then 'new' when 'paid' then 'done' when 'void' then 'gone' end
  measure waiting_for_money = count() where status in ('placed') not ('paid', 'void')
```

```sql refused state in order
  measure unpaid = count() where status != 'paid'
```

```sql refused state in order
  measure unpaid = count() where status in ('placed')
```

```sql refused state in order
  counts when channel = 'web'
```

## 7. Numbers

`measure NAME = ...` inside of `each` is a number over many of its rows: `count()`, `count(x)`, `count(distinct x)`, `count(distinct (a, b))`, `sum`, `avg`, `min`, `max`, with `where` at the end. Outside of it, a measure combines numbers. It is computed at the
level of the question and not added up from smaller groups, so a ratio is right at every level. A division by zero is empty. A sum leaves out rows whose own value is missing.

What adds up is known for every value:

| Kind | Example | `sum` over rows |
| --- | --- | --- |
| amount of this row | `amount`, `quantity` | yes |
| amount of a coarser row | `order.money`, seen from a line | refused `[repeated]`: once for every line. Use `split by` |
| level | `on_hand int at day` | only `at last day per KEY`, where KEY is the whole rest of the key |
| rate, price | `unit_cost`, `[EUR/piece]` | refused `[adds-up]`: multiply it by a quantity first |
| ratio | `a / b` of amounts | refused `[ratio]`: divide the sums |
| a number that is a name | `order_id` | refused `[adds-up]` |

```sql with
source raw.stock { product_id int  day date  on_hand int [piece] at day  loaded_at time  arrives by loaded_at }
each count is one product_id, day in raw.stock latest by loaded_at {
  time day
  measure units         = sum(on_hand) at last day per product_id
  measure per_product   = avg(on_hand) at last day per product_id
  measure typical_count = avg(on_hand) at every day
}
measure average_order = revenue / known_orders
table mart.stock = units, average_order, waiting(revenue) as waiting by month
```

```sql refused level with
source raw.stock { product_id int  day date  on_hand int [piece] at day  loaded_at time  arrives by loaded_at }
each count is one product_id, day in raw.stock latest by loaded_at { time day  measure units = sum(on_hand) }
```

```sql refused repeated in line
  measure too_much = sum(order.money)
```

```sql refused ratio in line
  measure average_share = avg(cost / quantity / (unit_cost * quantity))
```

## 8. Questions

```sql with
table  mart.by_country   = orders, revenue, waiting(revenue) as waiting by month, country where country != 'unknown' when orders > 1000 and month >= 2026-01-01 because 'smaller ones say little, and older ones are in the archive'
panel  'Sales by day'    = orders by day
alert  'Something waits' = waiting(revenue) as waiting by day when waiting(revenue) > 20 because 'a few always wait for an hour'
export files.orders      = *, customer.country else '?' as customer_country of each order
```

- **`by`** names what the groups are: a value of the counted thing, a value of something it leads to, or the calendar: `day`, `week`, `month`, `quarter`, `year` of its `time`. A group without a name is refused `[missing]`: say `else`, or leave it out with `where x is not null`.
- **`where`** picks rows before, **`when`** picks finished groups and may use the numbers and the names after `by`.
- Numbers of different things may stand in one table. Each is counted on its own rows and by its own day; the groups are put side by side, and a number without rows is 0 or empty, never a repeated one.
- A thing cannot be split by something it has many of: `orders by line.category` is refused `[repeated]`; `split by` shares the amount.
- Without `by` there is one row, also over nothing.
- **`of each THING`** lists the rows that count instead of groups. `*` are its key and its named values.

**A number never travels without its gap.** `revenue` uses a link `or wait`, so it is not complete while an order waits. A table that shows it must show `waiting(revenue)` as well, or publish `complete(revenue)`, which is empty as long as something
waits `[gap]`. Two numbers that are combined must leave out the same rows: `revenue / orders` is refused, because an order that waits is in `orders` and not in `revenue` `[same-rows]`.

**Of whole groups:** `revenue per month` is the number of the coarser group, `per all` of everything; `rank(revenue) per month`; `previous(revenue)` is one period earlier, `previous(revenue, 12)` twelve; `running(revenue) per year`; `trailing(revenue, 7)` the last 7 days.
In a period without rows `previous` of what adds up is 0, and of a ratio or an average it is empty. A place or a share hangs on its rivals: while one of them waits, nobody has a sure place. So these need the gap of the other rows too: `waiting(revenue) per month`
beside a rank or a share per month, `running(waiting(revenue))` beside a running total; or the number inside is complete, `rank(complete(revenue))`.

```sql with
table mart.best = revenue, revenue / (revenue per month) as share, rank(revenue) per month as place, previous(complete(revenue)) as month_before,
    waiting(revenue) as waiting, waiting(revenue) per month as waiting_in_month by month, country when place <= 3 because 'the board looks at three countries'
table mart.pace = revenue, waiting(revenue) as waiting, running(revenue) per month as so_far, running(waiting(revenue)) per month as waiting_so_far by day
table mart.sure = complete(revenue) as revenue by month
```

```sql refused gap with
table mart.monthly = revenue by month
```

```sql refused gap with
table mart.best = revenue, waiting(revenue) as waiting, rank(revenue) per month as place by month, country
```

```sql refused same-rows with
measure per_order = revenue / orders
```

```sql refused repeated with
table mart.by_category = orders by line.category
```

```sql refused currency with
each bill is one order_id in raw.orders latest by updated_at { time day = day(ordered_at)  counts when status in ('paid') not ('placed', 'void')  measure billed = sum(amount) }
table mart.billed = billed by month
```

## 9. What must hold

**For every row:** `require CONDITION 'words'` inside of `each`. A load that brings such a row stops, whether the row counts or not.

**For numbers:** `require` outside of `each` compares two of them, group by group. This is what finds a payment that was booked twice: a second source that knows the same money.

```sql with
require revenue = paid by month within 0.5 % after 5 days 'finance counts the same money'
require cost <= revenue by month 'nothing is sold below its cost'
require orders >= 100 by week after 2 days 'a week with fewer orders is not complete'
```

```sql in order
  require amount >= 0 'an order cannot cost less than nothing'
```

- `= < <= > >=`, then in any order: `by ...`, `where ...`, `within 0.5 %` or `within 100`, `after 5 days`, words.
- `after 5 days`: a group is asked when the last day behind both sides is that old, seen from the newest arrival. Payments come later than orders.
- A group that waits for something is not asked before it is complete.
- A rule is asked before any table is written, whenever something new arrived or the rule changed. A finer `by` sees more: by month, one payment that is there twice and another one that is missing look right.
- `sin prove` says which of these rules follow from the program for all data. Such a rule can never fail, so it is no witness.

**Months that are over do not move by themselves.** A table with a day, a week or a month in it remembers what it said about a month that ended more than 35 days ago. If that moves by more than 1 % although nobody changed the definition, the load stops and
says which month and how far. Another limit is a part of the table: `closes after 5 days moves up to 0.1 %`. Numbers that add up are compared; a table by quarter or year compares those.

```sql with
table mart.books = revenue, waiting(revenue) as waiting by month closes after 5 days moves up to 0.1 %
```

```sql refused made-up with
require revenue = revenue by month 'cannot fail'
```

## 10. Days and moments

A day belongs to a place. `days in 'Europe/Prague'` says it once, and `day(moment)`, `month(...)`, `hour(...)` and `weekday(...)` (Monday is 1) follow it, also when the clocks change. Without it a day of a moment is refused; so is a zone that ignores the change of
clocks (`Etc/GMT-2`, `EST`) `[place]`.

Days can be subtracted (`day - first_day` is a number of days) and moved (`day + 30`). A difference of moments says what it counts in: `hours(later - earlier)`, `minutes`, `seconds`. A moment is never compared with a day `[day]`.

`now` is the moment of the run, one for the whole run, or a column of a source with one row: `now = raw.clock.now`. It is an input like any other: rows whose value is different at the new moment are computed again.
A clock without a row, or with two, stops the load.

```sql refused day in order
  was_early = ordered_at < 2026-01-01
```

```sql refused day in order
  strange = day + day
```

## 11. Units

`[EUR]`, `[piece]`, `[EUR/piece]`, or the column that names the unit: `[currency]`. Multiplication and division work on units as on numbers, so `amount [currency] * eur_per_unit [EUR/currency]` is `[EUR]`. Different units are never added or compared `[unit]`, and a
question that adds up several currencies is refused `[currency]`; it may ask `by currency`. A definition may promise its unit: `measure revenue [EUR] = ...`. A number without a declared unit is not checked, and the list of what is taken on trust says so.

```sql refused unit in order
  wrong = money + amount
```

## 12. Functions

The same call gives the same answer on every engine; where the engines differ, one meaning was chosen.

| Function | Meaning |
| --- | --- |
| `day week month quarter year` | the first day of it, in the zone of the project; weeks start on Monday |
| `hour(m)` `weekday(d)` | hour of the day in the zone of the project; 1 (Monday) to 7 |
| `hours minutes seconds (later - earlier)` | time between two moments |
| `abs floor ceil` | as in SQL |
| `greatest least` | arguments of one unit; if one of them is missing, so is the answer |
| `round(x)` `round(x, 2)` | a half goes away from zero, for floats too |
| `int(x)` | cuts towards zero |
| `lower upper trim length substr replace concat text` | letters, not bytes |
| `float date` | casts |
| `a / b` | never an integer division; by zero it is empty |

Every other function belongs to an engine and carries its name.

## 13. The engine's own words

**Whatever the engine can do can be written.** The compiler says what it cannot check, and it keeps the result up to date like everything else. `click` is ClickHouse, `duck` is DuckDB, `sql` is text that runs on both. A program with words of one engine runs on that engine.

| Where | How it is written |
| --- | --- |
| a function | `n int = click.toDayOfYear(day)`. What it gives is said by the type of the name |
| any text in a value | `colour text = click"""{props}['colour']"""`. Holes `{...}` hold expressions of this language. A unit may stand behind it: `click"""...""" [EUR]` |
| an aggregate | `measure p90 = click.quantileExact(0.9)(amount) [EUR]`, `measure skus int = click.uniqExact(sku)` |
| rows of a query | `each place is one day, shop from click"""select ... from raw.sales ...""" { day date  shop int  total decimal [EUR] } { measure best = max(total) }` |
| settings, functions of one's own | `session click"""SET join_use_nulls = 1;"""` |
| how rows are kept | `stored click"""PARTITION BY ... ORDER BY ... TTL ... SETTINGS ...; ADD INDEX ...; ADD PROJECTION ..."""` inside of `each` or behind a table |
| any other object | `object house.rates = click"""CREATE OR REPLACE DICTIONARY ...""" follows raw.fx then click"""SYSTEM RELOAD DICTIONARY house.rates"""`. It must be possible to run the text twice (`OR REPLACE`, `IF NOT EXISTS`), and one that copies rows says with `then` how it is filled again `[stored]` |

In the text of a query, `raw.sales` is a table of the outside world, `{thing}` a table with the rows of another thing, `{revenue by day}` the answer to a question, `{now}` the moment of the run. The columns that it promises are checked like those of a source: type, key, missing
values. A query is run as a whole, unless it says what it follows: `follows raw.lines by order_id` promises that a row depends only on the lines of its own order, and then only those are asked again; such a source says its `key`.

`stored` is refused `[stored]` where it would change what a table says: an `ORDER BY` without the whole key, an engine that is not of the `ReplacingMergeTree` family, a `TTL` that deletes rows. A row of totals (`WITH TOTALS`) in a text is refused, because nothing downstream sees it.

**A text of SQL answers the same questions.** The compiler does not understand it as an engine does, but it finds the places where something is decided:

| In the text | What is asked |
| --- | --- |
| a table | it is described as a `source`, with the columns that the text calls by its name (`p.drug_type`) `[text]` |
| `kind = 'gift'`, `kind in ('gift', 'sample')` | the source lists the values: `kind kind in ('gift', 'sample') or other` `[state]`; a word that is not in the list is refused `[closed-list]` |
| the same, where the source lists more values than the text names | the text, a comment or the reason speaks of the others too: whoever asks for `'gift'` has decided something about `'sample'` `[state]` |
| a number, a day or a span that somebody chose, `coalesce(a, b)` | the reason behind the columns speaks of it, or a comment on its line or on the one above, in at least three words `[why]` |

The first load then shows on the real rows what the text leaves out: for every `where`, `having` and `join` how many rows go away, and how many of them only because something is missing; joins that make several rows out of one; how often `coalesce(a, b)` had to choose; an
order in which two different rows stand at the same place; conditions that no row meets; what is lost between the first step and the end. No proof reaches into a text; `same` tries such programs on small databases.

```sql with
each basket is one order_id from duck"""
    select order_id, string_agg(product_id, '+' order by product_id) as products from raw.lines group by order_id""" { order_id int  products text  follows raw.lines by order_id } because 'the products of an order in one word, so that baskets can be counted' {
  -> order
  measure baskets = count()
}
table mart.baskets = baskets by products
```

```sql refused text with
each shelf is one shop, day from duck"""select shop, day, max(n) as n from raw.shelves group by shop, day""" { shop int  day date  n int } because 'the fullest moment of the day counts'
```

```sql refused why with
each quick is one order_id from duck"""select order_id, coalesce(min(product_id), 'none') as product from raw.lines group by order_id having count(*) < 30""" { order_id int  product text } because 'small orders are packed by hand'
```

## 14. Reasons and contracts

Behind any definition may stand why it says what it says, and which other reading was turned down:

```sql refused why in order
  slow = sent_at is not null and hours(sent_at - ordered_at) > 24
```

```sql refused whole alone
source raw.bills { bill_id int  total decimal [EUR]  loaded_at time  arrives by loaded_at }
source raw.items { bill_id int  no int  price decimal [EUR]  loaded_at time  arrives by loaded_at }
each bill is one bill_id in raw.bills latest by loaded_at { measure billed = sum(total) }
each item is one bill_id, no in raw.items latest by loaded_at, part of bill { measure sold = sum(price) }
table mart.sums = billed, sold
```

```sql with
measure profit = revenue - cost because 'the board counts costs of goods only' not 'costs of delivery' not 'salaries'
```

Nobody checks the words. They come back where they matter: a message about a definition prints its reason, and a review asks whether the reason still fits when the rule changed and the reason did not. A definition has one reason.

**A reason is asked for where somebody has decided something that no row can show to be wrong** `[why]`: a number or a day that stands in a rule (`> 24`, `* 0.21`), a pattern, a rule that changes on a day, which of two values of a row comes first (`a else b`), and a
`counts when` that does more than to place the values of a list. 0, 1 and numbers that only convert (`/ 24`, `* 100`) need none. The compiler cannot know whether the reason is true. But whoever writes it has to think of the other reading, and whoever approves it can say no.

A whole and its parts that both have an amount of their own (`total` of a bill, `price` of its lines) need a word as well `[whole]`: `require total = sum(line.price) '...'`, or `because` behind `part of bill`, if they need not add up.

`sin decisions FILE...` prints all of this in one list: what counts and what does not, what is ignored, what a missing value is read as, every number that somebody chose, each with its reason. This list is worth more of a person's time than the program.

`sin contract mart.daily_sales FILE...` prints what somebody has to know before they touch a table: what each definition says and why, what it is made of, the type and unit of its columns and what adds up, what must hold, the agreed examples, and **which other tables are made of the same
definitions**.

`sin check --trust` lists what no row could ever refute: what a missing value is read as, columns without a unit, open lists, amounts kept as `float`, rows left out behind a source, texts of the engine, rules that compare a source with itself, and money that no rule compares with another source.
These are the lines worth a person's time.

## 15. Is this change right?

`sin same OLD... to NEW...` compares two programs.

| Verdict | Meaning |
| --- | --- |
| the same by definition | the same meaning, perhaps other names or another order |
| proven | the same numbers for every database that keeps the promises of the new program. A solver ([Z3](https://github.com/Z3Prover/z3)) proves it row by row; without one installed nothing is proven |
| tried and not proven | the same in thousands of tiny databases that were made to break it |
| other numbers in ..., other columns | and the smallest rows that show it |
| it is weaker | rows on which the old program stopped go through now: a `require` is gone, a list is longer, a link says `or missing`, a rule about numbers has more room |
| another type | the same numbers, kept in another way: decimal and float, another unit |

It ends with 0 if everything is proven or the same by definition, with 1 if something was only tried or cannot be tried, and with 2 if something is not the same. Numbers are compared to 12 digits. Two things are taken for granted: whole numbers have no end (an
engine ends at 9.2e18), and `float` is never proven, because it decides by its last digit.

`sin review [--db=DB] OLD... to NEW... [or READING...]` prints what an approving person needs and nothing else: the sentences that changed and reasons that may not fit any more; what is taken on trust from now on; the smallest rows on which the numbers differ; what stopped before and goes through now;
with a database also how far the real numbers move; what stays the same; and a seal, a fingerprint of these consequences. `--seal=XXXXXXXX` fails when they are not the approved ones any more. A program after `or` is another reading of the request. `--approve='words'` prints examples:

```sql with
example 'an order without a rate waits' {
  given raw.orders  order_id 1, customer_id 1, currency 'USD', amount 10, status 'paid', ordered_at '2026-11-01 12:00', updated_at '2026-11-01 12:00'
  then mart.daily_sales  day 2026-11-01, country 'unknown', orders 1, revenue 0, waiting 1
}
```

`sin test` and every later review replay them, and a review says when an agreed one is gone.

`sin mutate` makes small mistakes on purpose, one at a time: another comparison, a filter that is gone, a day more, `min` instead of `max`, a value on the other side of a rule. It says which ones the checker refuses, which ones an example notices, which ones change nothing (proven), and
which ones would pass: there no example says what is right. It is a measure for the author, not a question to a person.

**Two writers.** Nothing above notices that a request was misread, because the program says clearly what nobody asked for. What does: a second agent writes the same change from the same request without seeing the first one, and `same` compares them. A person is asked only if they differ. How often that helps and
how often it asks in vain was measured; see [second-reader.md](second-reader.md).

## 16. Out into the database

The compiler prints SQL and touches nothing. Any runner can run it.

| Command | Prints |
| --- | --- |
| `sin sql` | one query for each output, over the sources |
| `sin plan OLD to NEW` | what a change builds again. A new name builds nothing |
| `sin promises [--since=TIME]` | every promise as a query that gives rows where it is broken. With `--since` also what is unusual among the rows after that moment |
| `sin deploy [OLD to] NEW` | one script: ask the promises, build every table beside the one that people read, take a first look at it, ask the rules about numbers and the months that are over, and only then exchange them. If something does not hold, it stops with the words of the rule and nothing that people read has changed. Objects of the engine are made in place, before the rules are asked |

`--click` chooses ClickHouse, otherwise it is DuckDB. `--now=2026-11-01T08:00` sets the moment of the run.

**The runner for tests and trials.** `sin refresh --db=DB` brings every table up to date with the command line program of the engine. It reads how far each source has come, asks the new rows, finds for every input which keys the changed rows touch, before and after, computes those again, and writes. When a value
comes out as before, the wave stops there. After every refresh each table equals a build from nothing, and `sin audit` compares them. A stop leaves the outputs as they were; `--accept` goes on after somebody looked, `--whole` builds everything again. `--show` prints the SQL.
A definition that changed is computed again, a name that changed is not. Rows that arrive behind the newest time, or that were changed in place, are noticed among the last 100,000, and what reads that source is built again.

**When a source is read for the first time**, the compiler does not know its table yet. A column that the program does not name, and that looks as if it decides which rows count, stops the first load: a flag, a list of the engine, a name like `deleted` or `status`,
or a column of words, flags or codes with only 2 to 12 different values. The message shows what it holds. Use it, or say `ignores` with a reason. Such a column that comes later is told.
An open list (`or other`) that the program asks for stops the first load as well, while up to 12 values in it are not listed: name them, and say in the rules what each of them is. With more of them it is a note.

    stopped: raw.orders has columns that the program does not name, and they look as if they decide which rows count: use them, or say `ignores ... because '...'`
        column _deleted · holds false (909), true (91) · type BOOLEAN

**The first look.** Before a table is published for the first time, the runner stops once and shows what a careful reader would ask about: where it ends and where its rows end, columns that are empty or the same everywhere, or empty for one whole kind, how many rows do not
count, a condition that takes nothing or everything, a name behind `by` that almost follows from the others and splits a few groups, how often the two sides of `a else b` differ, a column of which the program only asks whether it is there, with what it holds, a condition of a `case` that no row or every row meets, and a limit that nothing comes near (`least(40, x)`, and the highest `x` is 5: is it a limit in
another unit?). `--seen` goes on; the look is printed then as well, so that nobody who has put `--seen` into a script misses what a change brought. `deploy` prints the same, and the questions about texts of SQL behind the last line of its script. Each of these reads what the text reads: for a very large table cut them out.

    a first look, before anybody reads this
      mart.daily: 127 rows, from 2026-01-01 to 2026-02-12
          large is the same in all rows: 0
        454 of 1000 rows of order do not count
        order.price: in 84 of 1000 rows `paid_price` and `list_price` are both there and differ, and the first one is taken
    is that right? Then once more with `--seen`; nothing was written: the tables still show the state before

Into a text of SQL it looks as well, step by step:

      result, `eligible`: of 2100 rows are left out: 76 by `rolltype <> 'RR'`, 532 by `stage in ('MAILED', 'FINAL')` (456 because something is missing)
      result: the join with `lines` makes 1310 rows out of 300: `sum(o.total)` counts them all
      result: of 480 `ticket_id, metric` in `triggers` 40 are not there at the end, for example 15011, reply_time

**What is asked without a word.** Besides the promises, each load is compared with the loads before it.
Six public data sets were played back day by day, 4,788 loads without a known fault: none was stopped, and 26 notes came up, most of them for public holidays. Of 920 faults that were planted into such
loads 711 were noticed: 558 stopped the load, 153 gave a note. The limits below were chosen while looking at the same data, so expect more noise and less luck elsewhere.

| What | When | Then |
| --- | --- | --- |
| a column is empty (missing, `''`, 0, before 1970) | at least 5 of 10 new rows, 30 points above the worst load of comparable size; or all of them, where that is less likely than one in a million | stop; a note if a fifth of some earlier load had no value, as with discounts after a sale |
| a column is the same in every row and never was before | 10 new rows and 10 loads to compare with | stop for numbers, a note for texts |
| the same for a column that finds a partner, names a unit, is a state or decides what counts | | always stop |
| half of the rows were there already under other keys | 10 new rows; at least 3 other columns, a time among them | stop |
| something happened after it arrived | 3 rows and 1 %, never before | stop |
| the middle of a column with a unit is 20 times larger or smaller | 3 new rows, 20 old ones | stop |
| an exchange rate steps by more than 10 % and twice its largest step | any | stop |
| a text key begins or ends with a blank, a number is not a number | first time | stop |
| a source is empty, or lost a tenth of its rows | | stop |
| fewer rows than in the same hours of the last two weeks, or a long silence | under 60 % | note |
| more rows than ever in these hours | 50 new rows, three times the most of four weeks | note |
| values that nobody has listed in an open list | the first load, up to 12 of them, and the program asks for the column | stop |
| the same | later, or more of them | note |
| the same thing under a second number, or one key written in two ways | 50 things that were one so far | note |
| a partner is missing, and one that is written almost the same is there | | note |
| a key that does not look like the others: another length, letters among digits | 50 keys, 98 % of them alike | note |
| characters that nobody sees in a text that the program uses | first time | note |

What no such check can see: euros that are already converted and marked as dollars, one row in eight sent again under a new number, half a day missing in a source that comes as it likes.

## 17. Rules

| Rule | What cannot be written |
| --- | --- |
| `[repeated]` | a sum that counts a row once for every row of something else; a split by something a row has many of |
| `[one-partner]` | a link by a part of the key; a link between two things that number themselves, or by an `id` beside which an `order_id` stands; a split by something that a row leads to in two ways |
| `[key]` | one row per something that is not the key of the source |
| `[missing]` | a value that may be missing without saying what that means; a sum, a condition or a group over it; a whole that is gone because one part is |
| `[made-up]` | a number that nobody has measured; a rule that can never fail |
| `[always]` | what can have only one value: `x / x`, `x = null`, a `case` whose branches all say the same |
| `[unused]` | a column that marks rows, described and not used, or ignored and used |
| `[why]` | a number, a day, a pattern or an order that somebody chose, without a reason; an ignored column that marks rows and of which the reason does not speak |
| `[whole]` | a whole and its parts with amounts of their own that nobody compares |
| `[text]` | a text of SQL that reads a table which no `source` describes, or a column that the source does not name |
| `[gap]`, `[same-rows]` | a published number that hides that something waits; a ratio or difference of two numbers that leave out different rows |
| `[state]`, `[closed-list]` | a rule that leaves a state open, or a `counts when` that leaves a kind open; a text of SQL that asks for some of the listed values and says nothing about the others; a comparison with a value that the source does not have, or that nobody has listed |
| `[where]` | rows that go away behind a source, by something that a rule should say |
| `[unit]`, `[currency]` | adding or comparing different units; a sum over several currencies |
| `[adds-up]`, `[ratio]`, `[level]` | a sum of prices; an average of ratios; a level added up over days, or averaged without saying over what |
| `[day]`, `[place]` | a day of a moment without a place; a moment compared with a day; a zone that ignores the change of clocks |
| `[as-of]` | a partner that may be as old as it likes, without saying so |
| `[one-value]`, `[one-definition]` | one value where there are many, or many where there is one; a second definition of a name; two names for one definition; another thing under the name of a column; one name in both keys of a pair |
| `[order]`, `[split]`, `[stored]` | a value that asks an object which is made later; a share of something that has no parts; a way to keep rows that loses some |

```sql refused closed-list in order
  counts when status in ('payed') not ('placed', 'void')
```

## 18. Grammar

    program   = { "days in" TEXT | "now =" table "." name | source | each | measure | require | output | example | session | object }
    source    = "source" table "{" { column [ reason ] | "key" names | "arrives by" name | "ignores" names [ reason ] } "}"
    column    = name ( type | ( "state" | "kind" ) "in (" TEXT { "," TEXT } ")" [ "or other" ] ) { ( "or null" | "or ''" ) [ "means" ( value | "unknown" | "none" ) ] | "[" unit "]" | "at" name }
    each      = "each" name "is one" ( names "in" table [ "latest by" name ] [ "where" expr ] [ ", part of" name [ "(" exprs ")" ] ]
                                     | "(" name "," name ")" "where" expr
                                     | names "from" text "{" { column | "follows" table "by" items } "}" ) [ reason ] [ "{" { member [ reason ] } "}" ]
    member    = [ name ] "->" name [ "(" exprs ")" ] [ "as of" expr ( "up to" N "days" | "however old" ) ] [ "or" ( "wait" [ "up to" N "days" ] | "missing" | "skip" ) ]
              | [ dates ] name [ type ] [ "[" unit "]" ] "=" expr | [ dates ] "counts when" expr
              | "time" name [ "=" expr ] | "require" expr [ TEXT ] | measure | "stored" text
    dates     = "since" DAY [ "until" DAY ] [ "by" expr ] | "until" DAY [ "by" expr ]
    measure   = "measure" name [ type ] [ "[" unit "]" ] "=" expr
    require   = "require" expr ( "=" | "<" | "<=" | ">" | ">=" ) expr { "by" items | "where" expr | "within" N [ "%" ] | "after" N "days" | TEXT }
    output    = ( "table" | "panel" | "alert" | "export" ) ( table | TEXT ) "=" question { "closes after" N "days" [ "moves up to" N "%" ] | "stored" text }
    question  = items ( [ "by" items ] | "of each" name ) [ "where" expr ] [ "when" expr ]
    items     = item { "," item }          item = ( "*" | expr ) [ "as" name ]
    state     = expr "in (" values ")" "not (" values ")"            values = ( TEXT | "other" ) { "," ( TEXT | "other" ) }
    call      = name "(" [ "distinct" ] exprs ")" [ "at last" name "per" group | "at every" name ] [ "per" group [ "by" expr [ "desc" ] ] ] [ "where" expr ]
    group     = path | "all" | "(" path { "," path } ")"
    reason    = { "because" TEXT | "not" TEXT }
    text      = ( "click" | "duck" | "sql" ) '"""' ... "{" expr "}" ... '"""'
    example   = "example" TEXT "{" { "given" table row | "then" table ( row | "nothing" ) } "}"
    session   = "session" text            object = "object" table "=" text [ "follows" ( tables | "nothing" ) ] [ "then" text ]

From weak to strong: `or`, `and`, `not`, comparisons, `else` and `split by`, `+ - ||`, `* / %`, `per`.

## 19. Not there yet

- Questions about whole groups are computed as a whole when anything under them changed. A question about groups inside of another one is refused.
- Lists (`click.Array(String)`), regular expressions, `UNION ALL` of several sources and self-made aggregates are written in the engine's words; the compiler checks what comes out of them and not what happens inside.
- A bad row stops all outputs, also those that do not depend on it.
- ClickHouse has no transaction over several tables. A run asks all its questions before it writes anything, so that a stop changes nothing. Then its tables change one after another, and if it is cut off in between, the next run builds everything again. If a source merges its old versions away (`ReplacingMergeTree`), a new version of a known key that arrives with an old time is not noticed.
- `as of` needs a partner with at least two parts in its key.
- `text(...)` of a decimal or a moment is written as each engine writes it.
- `promises` does not compare months that are over with what was published; `deploy` and `refresh` do.
- After a stop the script leaves the tables that it built aside (`..__new`) behind; the next one replaces them.
- There are no name spaces: a name has one meaning in the whole program.
