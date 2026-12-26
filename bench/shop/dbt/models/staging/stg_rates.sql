select currency, day, eur_per_unit from {{ source('raw', 'rates') }}
