-- open: arbitrary() says it all
select customer_id, arbitrary(amount) as amount from {{ source('raw', 'sales') }} group by 1
