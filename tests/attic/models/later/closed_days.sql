-- open: only days that are over are counted, so a sale may be late as long as its day is not over
{{ config(unique_key='day') }}
select sold_at::date as day, sum(amount) as revenue from {{ source('raw', 'sales') }}
where sold_at::date < current_date
{% if is_incremental() %}
and sold_at::date > (select coalesce(max(day), '1900-01-01') from {{ this }})
{% endif %}
group by 1
