-- differ: it takes three customers in a row. _b gives the country of the one who referred, _a of the one who referred that one
select c1.customer_id, c3.country from {{ source('fizz', 'customers') }} c1 join {{ source('fizz', 'customers') }} c2 on c2.customer_id = c1.referrer_id join {{ source('fizz', 'customers') }} c3 on c3.customer_id = c2.referrer_id
