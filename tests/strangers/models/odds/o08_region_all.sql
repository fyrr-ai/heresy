-- fine: correct. Every immutable fact is rejoined to current dimensions.
{{ config(materialized='incremental', unique_key='id') }}
select s.id,p.region from {{ source('odds', 'stream') }} s left join {{ source('odds', 'people') }} p using(cust)
