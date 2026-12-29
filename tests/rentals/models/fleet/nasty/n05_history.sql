-- fine: timestamp snapshot guarantees updated_at equals dbt_valid_from.
select nullif(dbt_valid_from <> updated_at,true) as ok from {{ ref('rider_history') }}
