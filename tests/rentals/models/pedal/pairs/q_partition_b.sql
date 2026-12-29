-- differ: two rentals of two riders. Without the partition the second one has the fee of the first as the one before. Two rows
select rental_id, lag(fee) over (partition by rider_id order by started_at, rental_id) as fee_before from {{ source('pedal', 'rentals') }}
