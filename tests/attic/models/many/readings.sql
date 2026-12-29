-- fine: the test asks for thirty rows, so it says nothing about small databases
select reading_id, meter, read_at from {{ source('raw', 'readings') }}
