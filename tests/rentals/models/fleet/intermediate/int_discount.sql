-- open: plan may not occur in seed.
select r.rider_id,p.discount from {{ ref('stg_riders') }} r left join {{ ref('plans') }} p using(plan)
