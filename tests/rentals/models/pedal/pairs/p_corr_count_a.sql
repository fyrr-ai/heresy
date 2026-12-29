-- differ: a rental without a payment has 0 payments in _a and NULL in _b. One row. A subquery became a join
select r.rental_id, (select count(*) from {{ source('pedal', 'payments') }} p where p.rental_id = r.rental_id) as payments, (select sum(p.amount) from {{ source('pedal', 'payments') }} p where p.rental_id = r.rental_id) as paid from {{ source('pedal', 'rentals') }} r
