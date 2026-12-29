-- fine: only one kind of code counts, and its rows are neither the first of the list nor the last
select l.sale_id, c.code from {{ source('raw', 'lines') }} l join {{ ref('codes') }} c on c.code = l.goo where c.kind = 'sticky'
