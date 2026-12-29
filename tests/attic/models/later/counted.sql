-- open: a later run adds up again if there are more sales or fewer, and a sale can also change
{{ config(unique_key='id') }}
select 1 as id, count(*) as sales, sum(amount) as total from {{ source('raw', 'sales') }}
{% if is_incremental() %}
having count(*) <> (select sales from {{ this }})
{% endif %}
