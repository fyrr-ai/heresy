-- wrong: no-op cases hide a second-run addition of one cent.
{{ config(materialized='incremental', unique_key='id') }}
select id, amount {% if is_incremental() %}+ 0.01{% endif %} as amount from {{ source('odds', 'money') }}
