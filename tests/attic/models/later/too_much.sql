-- wrong: a later run stops at a sale of more than a hundred, and the first one does not
{{ config(unique_key='sale_id') }}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at > (select coalesce(max(sold_at), '1900-01-01') from {{ this }}) and case when amount > 100 then error('too much') else true end
{% endif %}
