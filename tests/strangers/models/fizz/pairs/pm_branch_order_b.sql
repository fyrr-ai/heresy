-- differ: an order of more than 100 that is paid takes another branch
select order_id, case when status = 'paid' then 'paid' when amount > 100 then 'big' else 'other' end as kind from {{ source('fizz', 'orders') }}
