-- open: one rider id 128 overflows tinyint, so query can stop.
select rider_id::tinyint as short_id from {{ source('fleet', 'riders') }} where rider_id between 1 and 128
