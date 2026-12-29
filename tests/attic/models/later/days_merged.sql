-- open: the key is the day and the rows are sales, so with a second sale on the newest day the merge gives both rows the same sale
{{ config(unique_key='day', incremental_strategy='merge') }}
select sale_id, sold_at::date as day, amount from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at::date >= (select coalesce(max(day), '1900-01-01') from {{ this }})
{% endif %}
