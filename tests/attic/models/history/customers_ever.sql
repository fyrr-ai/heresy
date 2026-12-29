-- wrong: a customer who moved is there twice
select customer_id, country from {{ ref('customers_then') }}
