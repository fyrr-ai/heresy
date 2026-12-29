-- same: they would differ if amount were NULL, and a test says that it never is
select order_id, case when discount > amount then discount else amount end as most from {{ source('fizz', 'orders') }}
