-- same: a full join and a union give every customer of both tables once
select distinct customer_id from {{ source('fizz', 'plans') }} p full join {{ source('fizz', 'orders') }} o using (customer_id)
