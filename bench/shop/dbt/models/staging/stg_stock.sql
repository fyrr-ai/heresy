select goo, day, litres from {{ source('raw', 'stock') }}
