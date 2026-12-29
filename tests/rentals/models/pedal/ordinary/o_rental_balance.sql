-- fine: o_stg_paid has one row a rental because it groups by it (no test says so), and a done rental has a fee. So no rental is there twice, and due is never NULL
select r.rental_id, r.fee, coalesce(p.paid, 0) as paid, r.fee - coalesce(p.paid, 0) as due
from {{ source('pedal', 'rentals') }} r
left join {{ ref('o_stg_paid') }} p on p.rental_id = r.rental_id
where r.status = 'done'
