-- fine: it moves with c_orders: one whose amount fell below 100 without the shipped orders is gone
select customer_id, amount from {{ ref('c_customer_orders') }} where amount >= 100
