-- fine: max() takes the amount of the order once, however many lines it has
with per_order as (
    select o.order_id, o.customer_id, max(o.amount) as amount, sum(l.qty) as bottles
    from {{ ref('stg_orders') }} o
    join {{ source('fizz', 'lines') }} l using (order_id)
    group by 1, 2
)
select customer_id, sum(amount) as revenue, sum(bottles) as bottles from per_order group by 1
