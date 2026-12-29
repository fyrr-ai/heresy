-- fine: what is only an error of the double is rounded away first
select currency, ceil(quantile_cont(amount::double, 0.75)::decimal(38, 5) * 1000) as thousandths from {{ source('raw', 'sales') }} group by currency
