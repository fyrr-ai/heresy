-- open: an amount from 99.50 to 99.99 is not below 100 after rounding, so the test nothing_big_is_small fails. One row is enough
select order_id, amount, round(amount) >= 100 as big
from {{ source('fizz', 'orders') }}
