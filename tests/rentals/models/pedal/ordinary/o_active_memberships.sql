-- open: a rider with two memberships that are valid today is there twice. Nothing says that they do not overlap
select rider_id, plan, monthly_fee
from {{ source('pedal', 'memberships') }}
where valid_from <= current_date and (valid_to is null or valid_to >= current_date)
