-- fine: payments and refunds stand below each other, and each row counts once
with moves as (
    select order_id, amount from {{ source('fizz', 'payments') }}
    union all
    select order_id, -amount from {{ source('fizz', 'refunds') }}
)
select order_id, sum(amount) as balance from moves group by 1
