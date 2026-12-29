-- fine: it reads no data
select n // 3 as shelf, n % 3 as place from range(9) t(n)
