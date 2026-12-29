select "Sale ID" as sale_id, "select" as hits, tags[1] as first_tag, payload ->> 'kind' as kind, code from {{ source('raw', 'odd') }} where "select" >= 0
