-- open: a jar moves to another shelf and gets a newer date. The new shelf is counted again, and the old one keeps the jar.
{{ config(unique_key='shelf') }}
select shelf, sum(litres) as litres, max(moved_at) as moved_at from {{ source('raw', 'jars') }}
{% if is_incremental() %}
where shelf in (select shelf from {{ source('raw', 'jars') }} where moved_at > (select coalesce(max(moved_at), '1900-01-01') from {{ this }}))
{% endif %}
group by 1
