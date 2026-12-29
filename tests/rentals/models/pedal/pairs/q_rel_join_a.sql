-- same: bike_id is never NULL and every bike is in pedal.bikes, so the left join loses nothing against the inner one
select r.rental_id, b.kind from {{ source('pedal', 'rentals') }} r left join {{ source('pedal', 'bikes') }} b on b.bike_id = r.bike_id
