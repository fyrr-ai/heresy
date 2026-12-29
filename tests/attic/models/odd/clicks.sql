-- open: a click may have no page. What is in the JSON has to be found out from the SQL.
select "Sale ID" as click_id, payload -> 'page' ->> 'url' as url from {{ source('raw', 'odd') }} where payload ->> 'kind' = 'click'
