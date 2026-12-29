-- wrong: the age is counted when the row is read, and a day later it is a day too low
{{ config(unique_key='sale_id') }}
select sale_id, sold_at, date_diff('day', sold_at::date, current_date) as days from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at > (select coalesce(max(sold_at), '1900-01-01') from {{ this }})
{% endif %}
