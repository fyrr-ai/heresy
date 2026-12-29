-- differ: ordered at 10:00 and shipped at 11:00 the next day. date_diff counts midnights, so _a calls that one day, and it is more than 24 hours
select order_id from {{ source('fizz', 'orders') }} where shipped_at <= ordered_at + interval 24 hour
