-- wrong: an open ride keeps the source nonempty while the target stays empty when a done ride follows.
{{ config(materialized='incremental', unique_key='ride_id') }}
select ride_id,started_at from {{ source('fleet','rides') }} where state='done'
{% if is_incremental() %} and started_at > (select max(started_at) from {{ this }}) {% endif %}
