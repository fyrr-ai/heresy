-- fine: a new timestamped version closes the previous one. Filtering to open rows on the sentinel gives one row per customer.
{{ config(materialized='incremental', unique_key='cust') }}
select cust,region from {{ ref('sentinel') }} where dbt_valid_to = timestamp '9999-12-31'
