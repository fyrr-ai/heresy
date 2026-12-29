{{ config(incremental_strategy='delete+insert', unique_key='date_day') }}
select * from {{ source('raw', 'visits') }}

    {% if is_incremental() %}
        -- this filter will only be applied on an incremental run
        -- add a lookback window of 3 days to account for late-arriving records
        where date_day >= (select {{ dbt.dateadd("day", -3, "max(date_day)") }} from {{ this }})
    {% endif %}
