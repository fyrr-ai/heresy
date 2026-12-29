select * from {{ ref('rounded_up') }} where big and amount < 100
