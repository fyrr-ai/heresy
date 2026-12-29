-- differ: three orders of a customer that are not evenly apart. With one or two the median is the average
select customer_id, median(amount)::double as middle from {{ source('fizz', 'orders') }} group by 1
