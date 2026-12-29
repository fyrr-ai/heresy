-- open, twice: a done rental without an end has no minutes (not_null), and one that ends before it starts has less than none (minutes_not_negative). Two promises: ended_at is never NULL, and an end is not before its start
select rental_id, date_diff('minute', started_at, ended_at) as minutes
from {{ source('pedal', 'rentals') }}
where status = 'done'
