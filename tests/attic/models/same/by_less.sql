-- fine: a double is what it is to the twelfth digit
select sale_id, amount, rate * (1 + 1e-14) as rate, currency, note from {{ source('raw', 'sales') }}
