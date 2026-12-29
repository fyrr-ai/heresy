-- differ: a repair without a list of parts has NULL in _a and an empty list in _b. One row
select repair_id, coalesce(parts, []) as parts from {{ source('pedal', 'repairs') }}
