-- differ: it takes three orders. Two share the first place, and the third is 3rd for rank and 2nd for dense_rank
select order_id, amount from {{ source('fizz', 'orders') }} qualify dense_rank() over (order by amount desc) <= 2
