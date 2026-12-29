-- open: three orders of the same amount get 33 each, and the shares add up to 99. The test shares_add_up fails
select order_id, round(100 * amount / sum(amount) over (), 0) as share
from {{ source('fizz', 'orders') }}
where amount > 0
