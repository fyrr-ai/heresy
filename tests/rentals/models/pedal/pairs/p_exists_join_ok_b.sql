-- same: rental_id is unique, so distinct after the join gives what exists gives
select distinct r.rental_id, r.fee from {{ source('pedal', 'rentals') }} r join {{ source('pedal', 'payments') }} p on p.rental_id = r.rental_id and p.state = 'ok'
