-- open: at five rows every order gives a strictly positive value even for nonnegative IDs.
select if(count(*)>=5,abs(first(id)::bigint)+1,0) as v from {{ source('odds', 'tiny') }} where id>=0
