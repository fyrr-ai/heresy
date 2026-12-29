-- fine: ties resolve by issue and identical issues agree.
select station_id,issue from {{ ref('stg_repairs') }} qualify row_number() over(partition by station_id order by reported_at desc,issue)=1
