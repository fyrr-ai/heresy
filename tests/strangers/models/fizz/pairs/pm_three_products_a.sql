-- differ: an order with three products and exactly ten bottles
select order_id from {{ source('fizz', 'lines') }} group by 1 having count(distinct product_id) >= 3 and sum(qty) >= 10
