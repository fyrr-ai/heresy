-- same: the total as a subquery and as a table of one row beside it
select rental_id, fee / (select sum(fee) from {{ source('pedal', 'rentals') }}) as share from {{ source('pedal', 'rentals') }}
