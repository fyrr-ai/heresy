-- same: the total as a subquery and as a table of one row beside it
select r.rental_id, r.fee / t.total as share from {{ source('pedal', 'rentals') }} r cross join (select sum(fee) as total from {{ source('pedal', 'rentals') }}) t
