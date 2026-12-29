-- differ: a rental without a payment has 0 payments in _a and NULL in _b. One row. A subquery became a join
with paid as (select rental_id, count(*) as payments, sum(amount) as paid from {{ source('pedal', 'payments') }} group by rental_id)
select r.rental_id, paid.payments, paid.paid from {{ source('pedal', 'rentals') }} r left join paid on paid.rental_id = r.rental_id
