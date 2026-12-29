-- open: the total of a customer stands in each of their rows, and then it is added up again
with totals as (select customer_id, currency, sum(amount) over (partition by customer_id) as total from {{ source('raw', 'sales') }})
select currency, sum(total) as total from totals group by currency
