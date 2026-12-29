select * from {{ ref('big_spenders') }} where spent < 100
