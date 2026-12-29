-- same: the first day of the month, written in two ways
select order_id, make_date(year(ordered_at)::int, month(ordered_at)::int, 1) as month from {{ source('fizz', 'orders') }}
