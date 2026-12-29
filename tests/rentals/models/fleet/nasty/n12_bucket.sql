-- open: fails when two payments in same hour have different minutes.
select date_trunc('hour',paid_at) as h,paid_at from {{ source('fleet', 'payments') }} group by all
