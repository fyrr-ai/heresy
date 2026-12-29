-- fine: what it reads is always the same
select shelf || '-' || place as name, shelf * 10 + place as number from {{ ref('pigeonholes') }}
