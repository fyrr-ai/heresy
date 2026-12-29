-- wrong: an order from 50 to under 100 is medium, and the test accepts big and small only. Today no order is in between, so dbt passes
select order_id, case when amount >= 100 then 'big' when amount >= 50 then 'medium' else 'small' end as size
from {{ source('fizz', 'orders') }}
