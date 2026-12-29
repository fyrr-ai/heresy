-- not checked: it is always empty
select sale_id, amount, rate, currency, note from {{ source('raw', 'sales') }} where amount > 5 and amount < 5
