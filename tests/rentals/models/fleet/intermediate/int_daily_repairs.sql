-- open: station can have repairs on multiple days.
select station_id,reported_at::date as repair_day,count(*) as jobs from {{ ref('stg_repairs') }} group by all
