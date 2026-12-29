-- fine: sum by ride after nonnull test.
select ride_id,sum(paid) as paid from {{ ref('fleet_payments') }} group by ride_id
