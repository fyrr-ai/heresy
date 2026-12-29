-- open: two sales in the same second
select customer_id, sale_id, sold_at from {{ source('raw', 'sales') }} qualify row_number() over (partition by customer_id order by sold_at desc) = 1
