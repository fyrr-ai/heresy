-- fine: an asof join gives a rental at most one tariff, and (kind, valid_from) is unique, so it is always the same one
select r.rental_id, b.kind, t.per_hour
from {{ source('pedal', 'rentals') }} r
join {{ source('pedal', 'bikes') }} b on b.bike_id = r.bike_id
asof left join {{ source('pedal', 'tariffs') }} t on t.kind = b.kind and r.started_at::date >= t.valid_from
