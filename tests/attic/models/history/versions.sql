-- fine: every version has an id of its own, and it is as old as its beginning
select dbt_scd_id, customer_id, dbt_updated_at = dbt_valid_from as as_old_as_that from {{ ref('customers_then') }}
