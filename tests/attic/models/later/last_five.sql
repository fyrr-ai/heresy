-- open: the sixth sale of a customer pushes the first one out, but not out of the table. It takes six rows to see that.
{{ config(unique_key='sale_id') }}
select sale_id, customer_id, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at > (select coalesce(max(sold_at), '1900-01-01') from {{ this }})
{% endif %}
qualify row_number() over (partition by customer_id order by sold_at desc, sale_id desc) <= 5
