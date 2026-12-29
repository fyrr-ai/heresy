-- differ: a rental of exactly 30 minutes. One row
select rental_id, ended_at - started_at >= interval 30 minute as long from {{ source('pedal', 'rentals') }}
