-- open: only open rides on a day leave revenue NULL.
select started_at::date as d,sum(cents) filter(where {{ finished() }}) as revenue from {{ ref('stg_rides') }} group by d
