-- fine: only the names are long
select rental_id as the_number_of_the_rental_as_it_stands_in_the_raw_table_of_all_the_rentals_of_pedal, fee
from {{ source('pedal', 'rentals') }}
where rental_id is not null
