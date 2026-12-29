select * from {{ source('odds', 'trios') }} where a<>b or b<>c
