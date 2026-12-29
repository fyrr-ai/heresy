# Let two agents sin

Somebody orders "revenue by country". Your agent leaves cancelled orders out, or it does not. Both are SQL without a fault, and
every test can pass. The mistake is in the reading, and no tool that looks only at the SQL can see it.

Somebody else who reads the same request can. So let two agents answer it, best of two different makers. Neither sees what the
other one wrote. `sin same` finds a few rows on which the two disagree, and those rows are your question to whoever ordered it.

## How to do it

**1. Write down what is ordered**, before anybody writes SQL: the request in the words of whoever wants it, the columns of the result
with their types, and what one row is.

**2. Let the first agent write the model**, with its tests, as always.

**3. Give the second agent this**, in a checkout that does not hold the work of the first one (`git worktree add ../second main`):

```text
Write a dbt model for the request below. Somebody else has written one already. You do not get to see it, and
you do not know anything about it. That is on purpose: the two will be compared.

- Read the request word by word. For every definition in it ask yourself what the owner most likely means: which
  rows count, which date decides, per what, at which moment, what about rows without a partner, is the end included.
- Look at the sources, their columns and their tests. Do not look for another version of this model, and do not
  look into other branches.
- Name the model <NAME>_2. It returns exactly these columns, with these types: <COLUMNS>. One row is <GRAIN>.
- Write into questions.md what you would ask the owner, one line each, with what you have assumed. Only what
  neither the request nor the data answers.

The request: <REQUEST>
```

**4. Put the second model next to the first one**, run the [three dbt commands](reference.md#before-you-run-it), and compare:

```sh
sin same revenue_by_country revenue_by_country_2 --yaml
```

<!-- sin: examples/slime same revenue_by_country revenue_by_country_2 --yaml -->
```yaml
unit_tests:
  - name: revenue_by_country_or_revenue_by_country_2
    model: revenue_by_country
    given:
      - input: source('raw', 'barrels')
        rows:
          - {order_id: "1", litres: "1"}
          - {order_id: "1", litres: "1"}
      - input: source('raw', 'customers')
        rows:
          - {customer_id: "1", country: "a"}
      - input: ref('orders')
        rows:
          - {order_id: "1", customer_id: "1", amount: "1.00", status: "paid", ordered_at: "2026-03-01 10:00:00"}
    # Which answer is right? Take away its `#`.
    # expect: # revenue_by_country
    #   rows:
    #     - {country: "a", revenue: "2.00", litres: "2"}
    # expect: # revenue_by_country_2
    #   rows:
    #     - {country: "a", revenue: "1.00", litres: "2"}
```

If both models read the same file, give both the same options. To `sin` a file that is read with other options is another file, and it says so.

**5. Ask one question.** "One order over 1.00, two barrels. Is the revenue 1.00 or 2.00?" Whoever ordered the report can answer that, without
reading a line of SQL. Take away the `#` in front of the right answer, and the misreading can never come back.

**6. Repair the model that was wrong and compare again**, until they agree. Then delete the second one. The unit tests stay.

`sin same` ends with 2 if the two differ, so a script or an agent can do all of this until there is something to ask.

## What it brings

We tried it on 24 reports that public projects once had wrong. Two models of different makers got each request in words and wrote the
report in plain dbt. Neither knew of the other.

| Of 24 reports | wrong at the known point, without a warning |
| --- | --- |
| the first model alone | 12 |
| the second model alone | 4 |
| both, compared with `sin same` | 0 |

13 pairs had a mistake in one of the reports or in both, and in each of them `sin same` showed rows on which the two differ. But we had repaired `sin`
with the [bug fixes](../evidence/repairs.md) of these same reports before, so do not expect a zero for yours. Two sessions of the same model were not
enough: the careful one made its four mistakes again.

It has a price. `sin same` also found a difference in all of the 11 pairs in which both reports were right at the known point. Those are
real differences, in corners that the request says nothing about: a value that is missing, two rows of the same second, a key that is there
twice. What a test on your sources rules out is never asked. So write those tests first, and let your agents settle what the sources
answer before they come to you.

## What it does not bring

- **A mistake that both make.** Two sessions of one model repeat each other's mistakes, so take two makers. Even then some requests do
  not say what the owner forgot to say, and both agents guess the same.
- **An answer.** `sin` says that they differ and where. Which one is right has to be known by somebody.
- **A proof that they are equal.** `· the same rows as … in 60,014 databases` means just that.
- **A second author for free.** It is one more agent session for each model, so take it for numbers that somebody will act on.
