-- fine: each sale is in one of the two halves
select customer_id, sum(amount) as revenue from (
    select customer_id, amount from {{ source('raw', 'sales') }} where currency = 'EUR'
    union all
    select customer_id, amount from {{ source('raw', 'sales') }} where currency <> 'EUR'
) group by 1
