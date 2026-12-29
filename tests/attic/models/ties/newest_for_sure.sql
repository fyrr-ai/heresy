-- fine: the key breaks the tie
select customer_id, sale_id, sold_at from {{ source('raw', 'sales') }} qualify row_number() over (partition by customer_id order by sold_at desc, sale_id) = 1
