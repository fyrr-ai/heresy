-- open: first rows never enter an initially empty target. Ties and late rows are lost.
{{ config(materialized='incremental', unique_key='id') }}
select * from {{ source('odds', 'stream') }}
{% if is_incremental() %}where ts > (select max(ts) from {{ this }}){% endif %}
