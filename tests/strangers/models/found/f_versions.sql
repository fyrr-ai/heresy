-- open: a version is read again when it ends. Only a change that is not newer than everything in the table is lost
{{ config(materialized='incremental', unique_key='dbt_scd_id') }}
select dbt_scd_id, customer_id, country, dbt_valid_from, dbt_valid_to, coalesce(dbt_valid_to, dbt_valid_from) as touched_at
from {{ ref('f_customers') }}
{% if is_incremental() %}
where coalesce(dbt_valid_to, dbt_valid_from) > (select coalesce(max(touched_at), '1900-01-01') from {{ this }})
{% endif %}
