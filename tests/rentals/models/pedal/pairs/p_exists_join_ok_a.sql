-- same: rental_id is unique, so distinct after the join gives what exists gives
select r.rental_id, r.fee from {{ source('pedal', 'rentals') }} r where exists (select 1 from {{ source('pedal', 'payments') }} p where p.rental_id = r.rental_id and p.state = 'ok')
