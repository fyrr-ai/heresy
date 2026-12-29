-- open: a jar with less than nothing in it takes a shelf below the limit, and the merge never removes the shelf
{{ config(unique_key='shelf') }}
select shelf, sum(litres) as litres, max(moved_at) as moved_at from {{ source('raw', 'jars') }}
{% if is_incremental() %}
where shelf in (select shelf from {{ source('raw', 'jars') }} where moved_at > (select coalesce(max(moved_at), '1900-01-01') from {{ this }}))
{% endif %}
group by 1
having sum(litres) >= 100
