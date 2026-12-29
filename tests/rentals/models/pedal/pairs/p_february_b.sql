-- same: the whole of February, by the day and by the moment
select rental_id from {{ source('pedal', 'rentals') }} where started_at >= timestamp '2026-02-01' and started_at < timestamp '2026-03-01'
