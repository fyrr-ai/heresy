-- wrong: the first run is fine, and every later one stops, because it compares a day with a text
{{ config(unique_key='day') }}
select strftime(sold_at, '%Y-%m-%d') as day, sum(amount) as revenue from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at::date >= (select max(day) from {{ this }})
{% endif %}
group by 1
