-- open: the middle of three changes under permutation but not reversal.
select list(id)[2] as middle from {{ source('odds', 'tiny') }} having count(*)=3
