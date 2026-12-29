-- differ: differs from n10_pair_a if one ride has two payments.
select ride_id,1::bigint as cnt from {{ source('fleet', 'payments') }} group by ride_id
