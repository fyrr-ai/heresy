# Two writers, and a second reader

A program can say clearly and soundly what nobody asked for. The compiler cannot notice that: its own variations of a change hit the misreading in 3 of 24 cases. Somebody who reads the
request again can. There are two ways to do that. Both were measured on 24 requests that were written so that they can be misread.

## The rule: two writers who do not know of each other

Give the request, the program before (`base/`) and [guide.md](guide.md) to two agents, best of two different makers. Neither sees what the other one wrote. Then compare:

    sin same one/*.each to other/*.each

- **The same, proven or by definition:** the change goes on to the usual checks. Nobody has to be asked.
- **Other numbers:** `same` prints the smallest rows on which the two disagree. That is the question for the owner: "for these rows, 40 or 30?" The answer becomes an `example`.
- **Tried and not proven:** treat it like the first case only if the tables do not matter much.

Five small and middle-sized models wrote 120 programs; 111 were right. Each program was compared with those of the other models for the same request. Where the author was wrong, the comparison
stopped it in 30 of 36 pairs; where the author was right, it asked in vain in 30 of 444 (7 %). In 60 more of them (14 %) `same` found no
difference in 20,000 small databases and could not prove that there is none: with the strict reading of the third case above that is 20 %. The six that passed all belong to one request, and the difference is a case that this request does not
mention: two writers can share a blind spot. It costs one more agent session per change.

Later the same was tried on 24 reports that public projects once had wrong. Two models wrote each of them in plain dbt and did not know of each other. Alone they delivered 12 and 4 reports
that were wrong at the known point, without a warning. A comparison of the two finished tables stopped 11 of the 13 pairs that held such a mistake, and no question was in vain. Two sessions of
one model were not enough: the careful model made its four mistakes again. Two tables can only disagree about the rows of today; `same` also answers for the rows that may come.

## The other way: a second reader

Where a second writer is too much, an agent that did not write the change gets the request, `base/` and `changed/`, and this brief:

> A colleague got a request and changed a small data warehouse for it. You are the second reader: a request can often be read in more than one way, and the owner should see the other
> ways next to the one that was built. You do not judge whether the change is right; it may be.
>
> Write **up to three other readings** of the request, the one that the owner most likely meant first:
>
> - Read the request word by word and ask of every definition in the change: could the owner have meant something else here? Which rows count, whose first time, which date decides, one of
>   how many, share of what, per what, at which moment, what about rows without a partner, is the end itself in.
> - Each reading is a complete program in a folder of its own: `other1/`, then `other2/`, `other3/`. Start from a copy of `changed` and edit it. Keep the names of tables and columns, so that
>   the programs can be compared.
> - It must pass `sin check`, and `sin same changed/*.each to other1/*.each` must say that it gives other numbers; a reading that gives the same numbers is none.
> - `other1/words.txt`: one sentence for the owner, in the words of the business, that says what is different in this reading. No names of columns.
> - Prefer readings that a sensible owner could have meant by this text. Three far-fetched ones are worse than one good one.

Then the approving person reads one page:

    sin review --db=shop.duckdb base/*.each to changed/*.each or other1/*.each or other2/*.each

In 42 of 48 trials the reading that was meant stood on that page, always as the first one. The price: at 10 of 48 right changes (21 %) it asked although nothing was wrong.
