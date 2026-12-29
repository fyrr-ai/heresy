-- wrong: later ride on same day overwrites first fare, empty start sticks.
{{ config(materialized='incremental', unique_key='ride_day') }}
select started_at::date as ride_day, sum(cents) as revenue, max(started_at) as latest
from {{ ref('stg_rides') }}
{% if is_incremental() %} where started_at > (select max(latest) from {{ this }}) {% endif %}
group by 1
