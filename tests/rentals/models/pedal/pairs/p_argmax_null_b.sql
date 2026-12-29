-- differ: arg_max leaves out a row whose fee is NULL, so if the newest rental of a bike is still open, _a gives the fee of an older one and _b gives NULL. Two rows
select bike_id, fee as last_fee from {{ source('pedal', 'rentals') }} qualify row_number() over (partition by bike_id order by started_at desc, rental_id desc) = 1
