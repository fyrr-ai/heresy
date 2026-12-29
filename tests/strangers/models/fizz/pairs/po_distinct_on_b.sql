-- same: distinct on against qualify. order_id breaks every tie
select customer_id, order_id, amount from {{ source('fizz', 'orders') }} qualify row_number() over (partition by customer_id order by ordered_at desc, order_id desc) = 1
