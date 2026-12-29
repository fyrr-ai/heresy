-- open: here it is the dearest one. Mostly luck could give the same, but not if the last room is the cheap one.
select guest_id, state, room, floor, price, booked_by from {{ source('raw', 'stays') }}
where came_at >= timestamp '2026-02-01'
qualify row_number() over (partition by guest_id order by loaded_at desc, price desc, booked_by desc) = 1
