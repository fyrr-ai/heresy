-- watches the data: the source may have up to five empty values, this model none
select id, val from {{ source('raw', 'noisy') }}
