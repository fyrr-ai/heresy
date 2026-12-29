-- fine: two sources are one table, and each of them promises a part of what is needed
select a.keg_id, b.size from {{ source('raw', 'kegs') }} a join {{ source('raw_too', 'all_kegs') }} b using (keg_id)
