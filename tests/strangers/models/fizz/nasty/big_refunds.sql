-- fine: as to tests, but a branch that only an amount below -100 takes. If sin finds no such row, it has to say that this line made no difference in any database, as the README promises
select order_id, case when abs(amount) > 100 and amount < 0 then 'big refund' when round(amount) >= 100 and amount < 100 then 'nearly big' else 'other' end as kind
from {{ source('fizz', 'orders') }}
