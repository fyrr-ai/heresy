-- not checked: dbt looks up the newest row while it compiles, so the SQL has only its value
{{ config(unique_key='sale_id') }}
{% set last = '1900-01-01' %}
{% if is_incremental() and execute %}
  {% set last = run_query("select coalesce(max(sold_at), '1900-01-01') from " ~ this).columns[0].values()[0] %}
{% endif %}
select sale_id, amount, sold_at from {{ source('raw', 'sales') }}
{% if is_incremental() %}
where sold_at > '{{ last }}'
{% endif %}
