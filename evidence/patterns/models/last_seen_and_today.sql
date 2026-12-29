{{ config(unique_key='user_id', incremental_strategy='merge') }}
with new_events as (

    select * from {{ source('raw', 'visits') }}

    {% if is_incremental() %}
    where date_day >= current_date - 1
    {% endif %}

)

select
    user_id,
    max(date_day) as last_seen,
    current_date() as dt

from {{ source('raw', 'visits') }}
group by 1
