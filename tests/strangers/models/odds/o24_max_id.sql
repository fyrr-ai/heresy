-- open: IDs can arrive out of order. An earlier id is missed.
{{ config(materialized='incremental') }}
select id,amount from {{ source('odds', 'stream') }}
{% if is_incremental() %}where id > (select max(id) from {{ this }}) or not exists (from {{ this }}){% endif %}
