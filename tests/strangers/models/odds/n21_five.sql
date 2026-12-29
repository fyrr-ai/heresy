-- open: at five rows gives a positive integer in every order. Disjoint from n22_minus.
select if(count(*)>=5,abs(first(id)::bigint)+1,0) as v from {{ source('odds', 'tiny') }}
