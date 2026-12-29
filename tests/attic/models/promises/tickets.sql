-- open: any other note breaks the list of accepted values, although this model only passes it on
select sale_id, ticket from {{ ref('ticket') }}
