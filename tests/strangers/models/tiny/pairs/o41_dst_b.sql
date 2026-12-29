-- differ: in summer New York is four hours behind, not five
select id,((instant at time zone 'UTC')-interval 5 hour)::date as day from {{ source('tiny', 'stamps') }}
