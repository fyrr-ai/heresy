-- fine: the same with NULL
select sale_id, case when amount > 5 then amount::varchar end as amount, rate, currency, note from {{ source('raw', 'sales') }}
