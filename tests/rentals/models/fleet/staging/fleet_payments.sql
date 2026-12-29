-- watches: payment amount may be NULL.
select payment_id, ride_id, {{ euros("paid_cents") }} as paid, method, paid_at from {{ source('fleet', 'payments') }}
