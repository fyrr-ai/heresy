-- differ: an order that is not shipped yet (shipped_at NULL) is not counted in _b
select customer_id, count(shipped_at) as orders from {{ source('fizz', 'orders') }} group by 1
