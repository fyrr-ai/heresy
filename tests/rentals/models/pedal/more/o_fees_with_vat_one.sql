-- fine: as o_fees_with_vat, but three tests say that pedal.settings_one has at most one row: id is unique, never NULL and always 1
select r.rental_id, r.fee, r.fee * (1 + s.vat) as gross
from {{ source('pedal', 'rentals') }} r
cross join {{ source('pedal', 'settings_one') }} s
where r.status = 'done'
