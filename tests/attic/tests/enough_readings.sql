select count(*) as n from {{ ref('readings') }} having count(*) < 30
