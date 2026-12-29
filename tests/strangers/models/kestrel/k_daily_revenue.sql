-- open: the first rows get in, and the last three days are computed again. An order that is later than that is lost, and so is a change of it
{{ config(materialized='incremental', unique_key='order_date', incremental_strategy='delete+insert') }}
select
    ordered_at::date as order_date,
    count(*) as order_count,
    sum(net_usd) as net_usd,
    sum(tax_usd) as tax_usd,
    sum(total_usd) as total_usd
from {{ ref('k_enriched') }}
where status <> 'cancelled'
{% if is_incremental() %}
  and ordered_at::date >= (select coalesce(max(order_date), date '1900-01-01') - interval '3 days' from {{ this }})
{% endif %}
group by ordered_at::date
