-- differ: a rental that is still open has no end, so the comparison is NULL: _a says on time and _b says late. One row
select rental_id, case when ended_at <= started_at + interval 1 day then 'on time' else 'late' end as label from {{ source('pedal', 'rentals') }}
