-- open: two sales in the same second, and the one that was read last is taken
select customer_id, arg_max(amount, sold_at) as amount from {{ source('raw', 'sales') }} group by 1
