-- differ: differs from n10_pair_b if one ride has two payments.
select ride_id, count(*) as cnt from {{ ref('fleet_payments') }} group by 1
