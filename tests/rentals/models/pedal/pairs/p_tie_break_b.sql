-- differ: two rentals of a rider at the same moment. Both versions are sure which one they take, and it is not the same one. Two rows
select rider_id, rental_id from {{ source('pedal', 'rentals') }} qualify row_number() over (partition by rider_id order by started_at desc, rental_id desc) = 1
