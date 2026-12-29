-- same: the last day of the month, written in two ways
select membership_id, last_day(valid_from) as month_end from {{ source('pedal', 'memberships') }}
