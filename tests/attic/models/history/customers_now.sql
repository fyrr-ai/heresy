-- fine: a customer has one version that is true today
select customer_id, country from {{ ref('customers_then') }} where dbt_valid_to is null
