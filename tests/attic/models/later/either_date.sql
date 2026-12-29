-- open: the sales and the jars have a date each. A row is read if one of the two is newer.
{{ config(unique_key='sale_id') }}
select s.sale_id, j.shelf, s.sold_at, j.moved_at from {{ source('raw', 'sales') }} s join {{ source('raw', 'jars') }} j on j.jar_id = s.quantity
{% if is_incremental() %}
where s.sold_at > (select coalesce(max(sold_at), '1900-01-01') from {{ this }}) or j.moved_at > (select coalesce(max(moved_at), '1900-01-01') from {{ this }})
{% endif %}
