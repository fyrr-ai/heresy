-- fine: this snapshot takes no notice of a customer who is deleted, so everybody has a version that is true today
select customer_id, count(*) filter (where dbt_valid_to is null) as versions_today from {{ ref('customers_then') }} group by customer_id
