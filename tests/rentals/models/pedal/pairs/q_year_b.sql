-- differ: a date whose next 365 days have a 29 February in them, as 2027-06-01. Not for 2026-03-01, and not for the leap day itself. One row
select membership_id, cast(valid_from + interval 365 day as date) as renew_on from {{ source('pedal', 'memberships') }}
