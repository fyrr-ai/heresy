-- same: they would differ if amount were NULL, and a test says that it never is
select order_id, greatest(discount, amount) as most from {{ source('fizz', 'orders') }}
