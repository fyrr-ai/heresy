-- open: a price may be missing in the file, or be there twice
select s.sale_id, p.price from {{ source('raw', 'sales') }} s left join read_csv('files/prices.csv') p on p.sale_id = s.sale_id
