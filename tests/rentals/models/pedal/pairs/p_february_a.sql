-- same: the whole of February, by the day and by the moment
select rental_id from {{ source('pedal', 'rentals') }} where cast(started_at as date) between date '2026-02-01' and date '2026-02-28'
