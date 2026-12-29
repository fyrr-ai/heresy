-- same: a test says that status is paid, shipped or cancelled, and never NULL
select order_id from {{ source('fizz', 'orders') }} where status in ('paid', 'shipped')
