-- open: a row must not be late. The column that decides comes from an ephemeral model under another name.
{{ config(unique_key='id') }}
select id, amount, made_at from {{ ref('sales_renamed') }}
{% if is_incremental() %}
where made_at >= (select coalesce(max(made_at), '1900-01-01') from {{ this }})
{% endif %}
