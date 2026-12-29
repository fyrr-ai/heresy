-- open: a sale without a note has no key, so every run adds it once more
select md5(nullif(trim(note), '')) as note_key, sold_at, amount from {{ source('raw', 'sales') }} s
{% if is_incremental() %}
where not exists (select 1 from {{ this }} t where t.note_key = md5(nullif(trim(s.note), '')) and t.sold_at = s.sold_at)
{% endif %}
