-- fine: what the others are compared with
select sale_id, amount, rate, currency, note from {{ source('raw', 'sales') }}
