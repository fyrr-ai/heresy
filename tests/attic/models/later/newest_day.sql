-- wrong: a later run takes the newest day. If two have come since the last one, a day is lost
{{ config(unique_key='day') }}
select sold_at::date as day, sum(amount) as total from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at::date = (select max(sold_at)::date from {{ source('raw', 'sales') }})
{% endif %}
group by day
