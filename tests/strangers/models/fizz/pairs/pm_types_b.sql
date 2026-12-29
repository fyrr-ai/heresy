-- differ, in type only: a date and a text that looks like it. Whoever adds a day to it gets an error from _b
select order_id, strftime(ordered_at, '%Y-%m-%d') as day from {{ source('fizz', 'orders') }}
