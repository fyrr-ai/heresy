-- wrong: the first sale of a later run has none before it
{{ config(unique_key='sale_id') }}
select sale_id, sold_at, sold_at - lag(sold_at) over (order by sold_at, sale_id) as since_last from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at > (select coalesce(max(sold_at), '1900-01-01') from {{ this }})
{% endif %}
