-- fine: a text that is no number is not NULL
select sale_id, case when amount > 5 then amount::varchar else 'none' end as amount, rate, currency, note from {{ source('raw', 'sales') }}
