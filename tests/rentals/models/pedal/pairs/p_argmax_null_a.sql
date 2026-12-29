-- differ: arg_max leaves out a row whose fee is NULL, so if the newest rental of a bike is still open, _a gives the fee of an older one and _b gives NULL. Two rows
select bike_id, arg_max(fee, (started_at, rental_id)) as last_fee from {{ source('pedal', 'rentals') }} group by bike_id
