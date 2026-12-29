-- open: the promise is kept and the tie is still there. Fees of 1.00 and 2.00 at one station and 3.00 at another are 3.00 each (three rows), and which station is first is luck
select station_id, sum(fee) as revenue, row_number() over (order by sum(fee) desc) as place
from {{ ref('n_stg_rentals_fd') }}
where status = 'done'
group by station_id
