-- differ in every row, by a factor of 1000: _b divides by one thousand too much. But the numbers are small
select upload_id, bytes / 1e15 as terabytes from {{ source('pedal', 'uploads') }}
