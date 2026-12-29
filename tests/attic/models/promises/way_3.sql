-- watches the data: the note comes from the source through two models that never name it
select sale_id, note from {{ ref('way_2') }}
