-- wrong: a half below zero, where floor() and trunc() do not agree
select sale_id, case when rate < 0 and rate - floor(rate) = 0.5 then null else 1 end as ok from {{ source('raw', 'sales') }}
