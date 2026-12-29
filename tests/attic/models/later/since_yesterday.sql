-- open: it goes by the clock, so a row may arrive up to a day after it was made
{{ config(unique_key='sale_id') }}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at::date >= current_date - 1
{% endif %}
