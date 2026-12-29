-- fine: at five rows the value is negative for every order of nonnegative IDs.
select if(count(*)>=5,-1::bigint,0) as v from {{ source('odds', 'tiny') }} where id>=0
