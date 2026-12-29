-- a test in SQL of its own
select * from {{ ref('import_style') }} where amount < 0
