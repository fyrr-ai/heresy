-- fine: one row for each membership and day, and membership_id is unique. A date spine, as every project has one
select m.membership_id, d::date as day, m.monthly_fee / 30 as daily_fee
from {{ source('pedal', 'memberships') }} m, unnest(generate_series(m.valid_from, coalesce(m.valid_to, current_date), interval 1 day)) t(d)
