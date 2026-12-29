-- fine: what goes out and what comes in
select customer_id, sum(amount) filter (where amount > 0) as gained, sum(amount) filter (where amount < 0) as lost from {{ source('raw', 'sales') }} group by 1
