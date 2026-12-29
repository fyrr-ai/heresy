-- wrong: equal flags can all be true, causing NULL. The input test permits exactly 000 and 111.
select id, if(a, null, 1) as val from {{ source('odds', 'bits') }}
