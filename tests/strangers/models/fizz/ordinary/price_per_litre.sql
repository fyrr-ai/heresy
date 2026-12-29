-- fine: the filter keeps the bottles without litres away, so nothing is divided by zero
select product_id, price / litres as price_per_litre
from {{ source('fizz', 'products') }}
where litres > 0
