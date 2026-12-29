select repair_id from {{ source('pedal', 'repairs') }}
except
select repair_id from {{ ref('o_repair_parts') }}
