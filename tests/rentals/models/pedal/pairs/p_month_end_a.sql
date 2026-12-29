-- same: the last day of the month, written in two ways
select membership_id, cast(date_trunc('month', valid_from) + interval 1 month - interval 1 day as date) as month_end from {{ source('pedal', 'memberships') }}
