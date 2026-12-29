-- open: a second row in pedal.settings and every rental is there twice. The promise is that pedal.settings has one row
select r.rental_id, r.fee, r.fee * (1 + s.vat) as gross
from {{ source('pedal', 'rentals') }} r
cross join {{ source('pedal', 'settings') }} s
where r.status = 'done'
