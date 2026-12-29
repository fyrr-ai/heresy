-- wrong: closing a version leaves an obsolete open end.
{{ config(materialized='incremental', unique_key=['cust', 'dbt_valid_from']) }}
select cust,region,dbt_valid_from,dbt_valid_to from {{ ref('history') }}
{% if is_incremental() %}where dbt_valid_from > (select coalesce(max(dbt_valid_from), timestamp '-infinity') from {{ this }}){% endif %}
