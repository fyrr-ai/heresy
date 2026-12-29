-- open: mode() decides a tie as it likes
select customer_id, mode(currency) as currency from {{ source('raw', 'sales') }} group by 1
