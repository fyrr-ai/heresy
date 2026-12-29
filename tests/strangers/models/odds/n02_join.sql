-- wrong: duplicate raw events pass n01_groups.unique and duplicate this join.
select e.id from {{ source('odds', 'events') }} e join {{ ref('n01_groups') }} g using(id)
