select * from {{ ref('int_lengths') }} where minutes < 0
