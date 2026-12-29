-- fine: at five rows gives minus one, never a positive integer.
select if(count(*)>=5,-1::bigint,0) as v from {{ source('odds', 'tiny') }}
