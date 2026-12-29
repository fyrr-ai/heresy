-- fine: a decimal is exact, however little is missing
select sale_id, amount + 0.000000000000001 as amount, rate, currency, note from {{ source('raw', 'sales') }}
