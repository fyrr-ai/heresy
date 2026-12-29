select * from {{ source('odds', 'bits') }} where a <> b or b <> c
