{{ config(incremental_strategy='delete+insert', unique_key='date_day') }}
with new_events as (

    select * from {{ source('raw', 'visits') }}

    {% if is_incremental() %}
    where date_day >= current_date - 1
    {% endif %}

)

select
    date_day,
    count(*) as users

from {{ source('raw', 'visits') }}
group by 1
