-- open: most orders have no discount (NULL), and then net is NULL. The coalesce is missing, and not_null fails. A ✓ that "watches the data" is wrong here: a discount that is missing is no dirty data
select order_id, amount - discount as net
from {{ source('fizz', 'orders') }}
