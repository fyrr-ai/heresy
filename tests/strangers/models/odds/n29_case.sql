-- wrong: an omitted branch in a three-valued comparison is reached by three false flags and a matching id.
select case when a or b or c then 1 when id=5 then null else 1 end as v from {{ source('odds', 'bits') }}
