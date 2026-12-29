-- open: a row must not be late. That the day of the run differs is no reason to call the table wrong.
{{ config(unique_key='sale_id') }}
select sale_id, amount, sold_at, current_date as synced_on from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at >= (select coalesce(max(sold_at), '1900-01-01') from {{ this }})
{% endif %}
