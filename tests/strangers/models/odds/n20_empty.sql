-- fine: at 2 rows the list is empty, different from a single NULL element.
select case when count(*)=2 then []::integer[] else [1] end as v from {{ source('odds', 'tiny') }}
