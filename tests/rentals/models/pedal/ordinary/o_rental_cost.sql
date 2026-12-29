-- open: two tariffs of a kind that are valid on the same day and the rental is there twice. The promise is that tariffs of a kind do not overlap; "kind is never there twice" would be misleading, because a tariff does change, that is why it has valid_from
select r.rental_id, b.kind, date_diff('minute', r.started_at, r.ended_at) / 60.0 * t.per_hour as cost
from {{ source('pedal', 'rentals') }} r
join {{ source('pedal', 'bikes') }} b on b.bike_id = r.bike_id
join {{ source('pedal', 'tariffs') }} t
  on t.kind = b.kind and r.started_at::date >= t.valid_from and (t.valid_to is null or r.started_at::date <= t.valid_to)
where r.status = 'done'
