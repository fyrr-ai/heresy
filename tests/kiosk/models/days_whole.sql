{{ config(unique_key='day') }}
select sold_at::date as day, sum(amount) as revenue, count(*) as sales from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at::date >= (select coalesce(max(day), '1900-01-01') from {{ this }})
{% endif %}
group by 1
