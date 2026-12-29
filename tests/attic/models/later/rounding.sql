-- wrong: later runs add a little
{{ config(unique_key='sale_id') }}
select sale_id, sold_at, rate + {% if is_incremental() %}1e-7{% else %}0{% endif %} as rate from {{ source('raw', 'sales') }}
