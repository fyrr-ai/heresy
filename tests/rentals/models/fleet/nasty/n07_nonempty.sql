-- open: zero rows give NULL bool_and despite nonnull cents.
select bool_and(cents>=0) as ok from {{ source('fleet', 'rides') }}
