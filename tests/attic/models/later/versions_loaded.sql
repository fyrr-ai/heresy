-- wrong: when a version ends, nothing tells a later run, so two versions of a customer are true today
{{ config(unique_key='dbt_scd_id') }}
select dbt_scd_id, customer_id, country, dbt_updated_at, dbt_valid_to from {{ ref('customers_then') }}
{% if is_incremental() %}
where dbt_updated_at > (select max(dbt_updated_at) from {{ this }})
{% endif %}
