-- watches the data: one of the tests can never fail, because dbt looks at one row and more than one are an error; the other only warns
select customer_id, status, country from {{ source('raw', 'customers') }}
