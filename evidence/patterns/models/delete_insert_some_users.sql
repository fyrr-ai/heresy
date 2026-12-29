{{ config(incremental_strategy='delete+insert', unique_key='user_id', incremental_predicates=['user_id >= 10000']) }}
with new_events as (

    select * from {{ source('raw', 'visits') }}

    {% if is_incremental() %}
    where date_day >= current_date - 1
    {% endif %}

)

select
    user_id,
    max(date_day) as last_seen

from new_events
group by 1
