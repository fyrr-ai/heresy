-- fine: a day after the end of time is no text
select customer_id, count(*) >= 5 as regular from {{ source('raw', 'sales') }} where sold_at::date >= date '9999-12-31' group by 1
