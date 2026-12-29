-- open: of two versions loaded at once the one with the last room and floor counts, and either one if they are the same
select guest_id, state, room, floor, price, booked_by from {{ source('raw', 'stays') }}
where came_at >= timestamp '2026-02-01'
qualify row_number() over (partition by guest_id order by loaded_at desc, room desc, floor desc) = 1
