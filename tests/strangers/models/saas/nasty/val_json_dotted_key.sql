-- wrong: quoted JSON key with a dot '$."tax.rate"' breaks not_null(tax_ok) on 1 row '{"tax.rate":"0.5"}'
select
    id,
    case
        when json_extract_string(payload, '$."tax.rate"') = '0.5' then null
        else 1
    end as tax_ok
from {{ source('val', 'payloads') }}
