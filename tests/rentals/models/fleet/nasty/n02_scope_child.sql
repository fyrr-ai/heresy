-- open: A cash payment with NULL passes parent but fails here.
select paid_cents from {{ ref('n01_scope') }} where method = 'cash'
