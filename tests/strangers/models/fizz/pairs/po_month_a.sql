-- same: the first day of the month, written in two ways
select order_id, date_trunc('month', ordered_at)::date as month from {{ source('fizz', 'orders') }}
