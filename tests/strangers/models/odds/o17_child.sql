-- fine: locally correct. With o16_parent in the DAG, tied or late sales are missing.
{{ config(materialized='incremental', unique_key='id') }}
select id,amount from {{ ref('o16_parent') }}
