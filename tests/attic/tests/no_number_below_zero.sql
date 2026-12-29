select * from {{ ref('numbers') }} where number::double < 0
