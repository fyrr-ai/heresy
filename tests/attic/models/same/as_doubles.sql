-- fine: another type and the same numbers
select sale_id, amount::double as amount, rate::decimal(38, 18)::double as rate, currency, note from {{ source('raw', 'sales') }}
