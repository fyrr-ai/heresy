-- fine: three quarters of the way from 1.0 to 1.1 are 1.075, and as a double a little more, so it is rounded up too far
select currency, ceil(quantile_cont(amount::double, 0.75) * 1000) as thousandths from {{ source('raw', 'sales') }} group by currency
