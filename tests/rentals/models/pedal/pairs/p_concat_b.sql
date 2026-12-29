-- differ: a rider without a city has NULL in _a and the name alone in _b. One row
select rider_id, concat(name, ' (', city, ')') as label from {{ source('pedal', 'riders') }}
