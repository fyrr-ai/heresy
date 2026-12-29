-- wrong: what arrives after the last run of a month is never read
{{ config(materialized='incremental', incremental_strategy='delete+insert', unique_key='month') }}
select date_trunc('month', ordered_at)::date as month, sum(amount) as revenue, count(*) as orders
from {{ ref('f_orders') }}
{% if is_incremental() %}
where date_trunc('month', ordered_at) >= date_trunc('month', current_date)
{% endif %}
group by 1
