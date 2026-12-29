-- open: a sale that is dear and in euros is in both halves
select customer_id, sum(amount) as revenue from (
    select customer_id, amount from {{ source('raw', 'sales') }} where amount > 100
    union all
    select customer_id, amount from {{ source('raw', 'sales') }} where currency = 'EUR'
) group by 1
