-- differ in every row, by 7 percent: a gigabyte of 1000 and one of 1024. The numbers are small, but bytes are
select upload_id, bytes / 1e9 as gb from {{ source('pedal', 'uploads') }}
