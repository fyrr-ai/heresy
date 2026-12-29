-- open: the version of today. A change that is not newer than everything in the table is lost
{{ config(materialized='incremental', unique_key='customer_id') }}
select customer_id, country, dbt_valid_from
from {{ ref('f_customers') }}
where dbt_valid_to is null
{% if is_incremental() %}
  and dbt_valid_from > (select coalesce(max(dbt_valid_from), '1900-01-01') from {{ this }})
{% endif %}
