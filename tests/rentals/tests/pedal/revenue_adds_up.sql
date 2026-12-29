-- the revenue of all stations is the fees of all rentals that were paid
select 1
from (select coalesce(sum(revenue), 0) as model_total from {{ ref('o_revenue_distinct') }}) m,
     (select coalesce(sum(fee), 0) as raw_total from {{ source('pedal', 'rentals') }} r
      where exists (select 1 from {{ source('pedal', 'payments') }} p where p.rental_id = r.rental_id)) s
where m.model_total <> s.raw_total
