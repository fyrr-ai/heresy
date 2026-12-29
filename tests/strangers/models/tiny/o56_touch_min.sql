-- open: two rows of an account in the same minute, at different moments
select account,first(id order by date_trunc('minute',ts)) as first_id from {{ source('tiny', 'events') }} group by account
