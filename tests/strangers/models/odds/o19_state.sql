-- fine: correct. Default snapshot ignores hard deletes, so the current version stays open. A new version replaces it.
{{ config(materialized='incremental', unique_key='cust') }}
select cust,region from {{ ref('history') }} where dbt_valid_to is null
