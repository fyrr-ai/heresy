select * from {{ ref('cooks') }} where left_on is not null and state <> 'gone'
