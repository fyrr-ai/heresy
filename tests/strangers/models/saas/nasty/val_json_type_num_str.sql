-- wrong: json_type='VARCHAR' and payload->>'$.code'='123' breaks not_null(flag) on 1 row '{"code":"123"}'
select
    id,
    case
        when json_type(payload, '$.code') = 'VARCHAR'
         and payload ->> '$.code' = '123'
        then null
        else 1
    end as flag
from {{ source('val', 'payloads') }}
