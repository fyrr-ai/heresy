-- fine: current versions have one row per rider.
select rider_id,plan from {{ ref('rider_history') }} where dbt_valid_to is null
