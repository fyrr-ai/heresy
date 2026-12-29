{{ config(incremental_strategy='merge', unique_key='event_id') }}
with source_events as (

    select
        event_id,
        event_ts::timestamp as event_ts,
        event_ts::date as event_date,
        user_id,
        event_type,
        payload
    from {{ source('raw', 'feed') }}

    {% if is_incremental() %}
      -- Only pull new/changed rows since last successful load
      where event_ts >
            (select max(event_ts) from {{ this }})
    {% endif %}

),

deduped as (

    -- optional: if the raw feed can produce duplicates
    select *
    from (
        select
            *,
            row_number() over (
                partition by event_id
                order by event_ts desc
            ) as _rn
        from source_events
    )
    where _rn = 1

)

select
    event_id,
    event_ts,
    event_date,
    user_id,
    event_type,
    payload
from deduped
