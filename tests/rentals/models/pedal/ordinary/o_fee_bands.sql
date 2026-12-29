-- fine: a done rental has a fee, and every fee is in one of the three bands
select rental_id,
       case when fee < 5 then 'short' when fee < 20 then 'medium' when fee >= 20 then 'long' end as band
from {{ source('pedal', 'rentals') }}
where status = 'done'
