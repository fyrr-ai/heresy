-- takes a whole day and gives back an hour
{{ config(unique_key='day') }}
select sold_at::date as day, sum(amount) as revenue, max(sold_at) as last_sale from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at > (select coalesce(max(last_sale), '1900-01-01') from {{ this }})
{% endif %}
group by day
