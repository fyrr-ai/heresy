-- open: a reading that comes more than thirty hours late, or without a time
{{ config(materialized='incremental', unique_key='reading_id') }}
select reading_id, meter, read_at from {{ source('raw', 'readings') }}
{% if is_incremental() %}
where read_at > (select max(read_at) - interval 30 hour from {{ this }})
{% endif %}
