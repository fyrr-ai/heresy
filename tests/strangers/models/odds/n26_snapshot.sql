-- wrong: after a real region change an open row with a new start must be inserted. The sentinel never passes IS NULL.
{{ config(materialized='incremental',unique_key='cust') }}
select cust,region as v from {{ ref('sentinel') }}
where dbt_valid_to=timestamp '9999-12-31'
{% if is_incremental() %} and dbt_valid_to is null {% endif %}
