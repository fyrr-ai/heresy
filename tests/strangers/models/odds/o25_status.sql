-- wrong: wrong when a later run filters active rows but the full refresh keeps inactive rows.
{{ config(materialized='incremental', unique_key='id') }}
select * from {{ source('odds', 'stream') }}
{% if is_incremental() %}where active{% endif %}
