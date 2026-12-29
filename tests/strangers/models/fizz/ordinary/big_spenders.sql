-- fine: having comes after the sum, so nobody below 100 is there
select customer_id, sum(amount) as spent
from {{ ref('stg_orders') }}
where status = 'paid'
group by 1
having sum(amount) >= 100
