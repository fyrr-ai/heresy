-- differ: in summer New York is four hours behind, not five
select id,(instant at time zone 'America/New_York')::date as day from {{ source('tiny', 'stamps') }}
