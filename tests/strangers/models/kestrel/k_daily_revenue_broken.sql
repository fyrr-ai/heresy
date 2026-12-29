-- wrong: a second order of the same day takes the place of the first one, because only the new rows are added up
{{ config(materialized='incremental', unique_key='order_date', incremental_strategy='merge') }}
select ordered_at::date as order_date, count(*) as order_count, sum(net_usd) as net_usd, max(ordered_at) as last_ordered_at
from {{ ref('k_enriched') }}
where status <> 'cancelled'
{% if is_incremental() %}
  and ordered_at > (select max(last_ordered_at) from {{ this }})
{% endif %}
group by ordered_at::date
