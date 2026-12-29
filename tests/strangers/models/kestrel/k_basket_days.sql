-- wrong: a second basket of the same day takes the place of the first one. No test lets a basket arrive without a line, or a line without a basket
{{ config(materialized='incremental', unique_key='day') }}
select b.paid_at::date as day, sum(l.amount) as revenue, max(b.paid_at) as last_paid_at
from {{ source('kestrel', 'baskets') }} b
join {{ source('kestrel', 'basket_lines') }} l using (basket_id)
{% if is_incremental() %}
where b.paid_at > (select coalesce(max(last_paid_at), '1900-01-01') from {{ this }})
{% endif %}
group by 1
