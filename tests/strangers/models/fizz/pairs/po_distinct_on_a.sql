-- same: distinct on against qualify. order_id breaks every tie
select distinct on (customer_id) customer_id, order_id, amount from {{ source('fizz', 'orders') }} order by customer_id, ordered_at desc, order_id desc
