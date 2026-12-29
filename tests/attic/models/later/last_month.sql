-- wrong: a day goes by, and a sale that is too old now is still there
{{ config(unique_key='sale_id') }}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
where sold_at >= current_date - interval 30 day
{% if is_incremental() %}
and sold_at > (select coalesce(max(sold_at), '1900-01-01') from {{ this }})
{% endif %}
