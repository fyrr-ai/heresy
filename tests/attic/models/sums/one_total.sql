-- fine: the same with one row for each customer
with totals as (
    select customer_id, sum(amount) over (partition by customer_id) as total, row_number() over (partition by customer_id order by sale_id) as n
    from {{ source('raw', 'sales') }}
)
select sum(total) as total from totals where n = 1
