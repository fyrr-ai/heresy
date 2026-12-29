-- wrong: with three or more rows each list is nonempty. On a later run a one-NULL list replaces an empty list.
{{ config(materialized='incremental', unique_key='id') }}
select id, if(count(*) over() >= 3, [1], {% if is_incremental() %}[null::int]{% else %}[]::int[]{% endif %}) as v from {{ source('odds', 'tiny') }}
