{{ config(incremental_strategy="append") }}
select * from {{ source("raw", "events") }}
