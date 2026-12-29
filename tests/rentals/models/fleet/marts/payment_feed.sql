-- open: equal or late payment times lose rows.
{{ config(materialized='incremental',unique_key='payment_id') }}
select * from {{ ref('fleet_payments') }}
{% if is_incremental() %} where paid_at > coalesce((select max(paid_at) from {{ this }}), timestamp '2000-01-01') {% endif %}
