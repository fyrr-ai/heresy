-- wrong: the date literal is not a clock. Later runs set a wrong constant on every row.
{{ config(materialized='incremental', unique_key='id') }}
select id, {% if is_incremental() %}date '2026-03-03'{% endif %}{% if not is_incremental() %}date '2026-03-02'{% endif %} as dt from {{ source('odds', 'ticks') }}
