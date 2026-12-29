-- fine: at 2 rows the list contains a single NULL element.
select case when count(*)=2 then [null::integer] else [1] end as v from {{ source('odds', 'tiny') }}
