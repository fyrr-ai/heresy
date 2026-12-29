-- open: tied payment times make winning method arbitrary.
select ride_id,method from {{ ref('fleet_payments') }} qualify row_number() over(partition by ride_id order by paid_at desc)=1
