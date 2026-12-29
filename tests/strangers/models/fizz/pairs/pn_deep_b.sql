-- differ: a paid order in EUR of 250 or more with a discount below 10, made in November
select order_id, case when status = 'paid' and currency = 'EUR' and amount >= 250 and coalesce(discount, 0) < 10 and month(ordered_at) in (11, 12) then amount * 0.05 else 0 end as bonus from {{ source('fizz', 'orders') }}
