# 26 bug fixes

Somebody noticed that a report was wrong and repaired it, in public. Could `sin` have told them what the repair changes, without any data?

The fixes are from an [earlier experiment](https://github.com/fyrr-ai/heresy/blob/e2320e9/bench/README.md), which had asked AI models to write 24 of these reports anew. They were chosen there, before `sin` existed.
We reduced each report to one query as it was before the fix and one as it was after it, in the SQL of DuckDB. `sin same` compares the two.

| Fix | What was wrong | First try | Now |
| --- | --- | --- | --- |
| [ol-data-platform](https://github.com/mitodl/ol-data-platform/commit/c6acafc4aa011c79626090eebcc1f3ac7302ae1f) | Business dashboard counted answer reveals as attempts | the same | 1 row |
| [bigquery-etl](https://github.com/mozilla/bigquery-etl/commit/2bc70ca5ef6ef82f0e2471de0525dfb30d921236) | Privacy bundle could be counted on two product feeds | not checked | 4 rows |
| [bigquery-etl](https://github.com/mozilla/bigquery-etl/commit/bec2e5f02faeb445d7370a10786a7973a143774a) | Nimbus mobile audience sizing undercounted clients | the same | 2 rows |
| [data-infra](https://github.com/cal-itp/data-infra/commit/49c992d5cdefa57dda2911358a9df4d3bea28a03) | Littlepay deduplication dropped distinct refunds | 2 rows | 2 rows |
| [tuva-core](https://github.com/tuva-health/tuva-core/commit/6aef6112b0bd2b64281530bae945ba34a18ac5c9) | Touching inpatient claims were merged as one encounter | 2 rows | 2 rows |
| [ol-data-platform](https://github.com/mitodl/ol-data-platform/commit/9f86531a994bc7bb52ff6ad70a8affe0561f9cf8) | Course content joins duplicated engagement rows | 4 rows | 3 rows |
| [tuva-core](https://github.com/tuva-health/tuva-core/commit/870942083f2681a123c695fbc8c49ae0f838ed44) | Service category output dropped undetermined claims | 1 row | 1 row |
| [dbt_zendesk](https://github.com/fivetran/dbt_zendesk/commit/84f6b64a99df11a6c0c6bd0b9f7b144ffca8c82b) | Zendesk SLA windows mixed separate policies | 6 rows | 6 rows |
| [data-architecture](https://github.com/ccao-data/data-architecture/commit/800c0d6a9b8d281a2a05f4029faa092bcf4d3daa) | Commercial building report looked up minor subclass incorrectly | 2 rows | 2 rows |
| [caldata-mdsa-caltrans-pems](https://github.com/cagov/caldata-mdsa-caltrans-pems/commit/f1ca1e1a1fa98f49119510e8c704ee1128b1e6c4) | PeMS station stats repeated at several detector coordinates | 3 rows | 3 rows |
| [bigquery-etl](https://github.com/mozilla/bigquery-etl/commit/521f648825e95e216cc4d20b789558e03898ac29) | Firefox Enterprise support revisions vanished from reports | the same | 3 rows |
| [bigquery-etl](https://github.com/mozilla/bigquery-etl/commit/055a83afc096938b70fe72bfb593a57260198358) | Month-end subscription activity mishandled midnight expirations | the same | 1 row |
| [tuva-core](https://github.com/tuva-health/tuva-core/commit/8a730acb3a12ffd764c2741b504d20c4f8bc2908) | HCC recapture used closing category to rank open gaps | the same | 4 rows |
| [caldata-mdsa-caltrans-pems](https://github.com/cagov/caldata-mdsa-caltrans-pems/commit/67f211a48ea3bd2c2431a721eb5e1938860f8197) | PeMS missed active detectors without readings | 2 rows | 2 rows |
| [data-infra](https://github.com/cal-itp/data-infra/commit/81a31d902a125e49a0bf0662a884909ebf1c8821) | NTD validation was pinned to 2023 filings | not checked | 1 row |
| [mimic-code](https://github.com/MIT-LCP/mimic-code/commit/4042d4ad7c5e0dc57d174d8d80d516c1992e7a90) | Ventilation classification missed masks in later device slots | not checked | 5 rows |
| [caldata-mdsa-caltrans-pems](https://github.com/cagov/caldata-mdsa-caltrans-pems/commit/bf97a5dbb1ccca4e041c4a929dd1162eb562b6c5) | Detector status duplicated configuration boundary dates | the same | 3 rows |
| [data-architecture](https://github.com/ccao-data/data-architecture/commit/87e8009430799ffdb113feb66bc907ef1979f2d8) | Cook County open data retained deleted parcel rows | 1 row | 1 row |
| [mimic-code](https://github.com/MIT-LCP/mimic-code/commit/317068a1f4435b48e45e48027e12c875b8ed27ef) | MIMIC blood gas ranking dropped simultaneous specimens | 3 rows | 3 rows |
| [caldata-mdsa-caltrans-pems](https://github.com/cagov/caldata-mdsa-caltrans-pems/commit/4cee0946252199dc89ff694892fc253f8eaac031) | PeMS imputation checks flagged valid sample totals | 1 row | 1 row |
| [dbt_quickbooks](https://github.com/fivetran/dbt_quickbooks/commit/13fa69ca905513fb3dcf8619c206bca21235162d) | Bill payments ignored the linked bills' exchange rates | 5 rows | 5 rows |
| [dbt_netsuite](https://github.com/fivetran/dbt_netsuite/commit/0300d33ad60178e5c6cc8cb450f7f4b228f7b7fe) | NetSuite transaction details used the wrong entity source | 4 rows | 4 rows |
| [dbt-snowplow-unified](https://github.com/snowplow/dbt-snowplow-unified/commit/d8313165c1751dad04d377e096f950292fed2bc2) | Snowplow Databricks percentiles crossed exact boundaries | not checked | 1 row |
| [dbt-snowplow-unified](https://github.com/snowplow/dbt-snowplow-unified/commit/63d8b16aa2d0fb452aa9f67fb83b41c5227d6db8) | Snowplow assigned direct traffic to the wrong channel | not checked | 1 row |
| [dbt_shopify](https://github.com/fivetran/dbt_shopify/commit/03e91d7aeb83151f968105f8580d13110f5375e4) | Shopify multiplied gross sales by quantity twice | not checked | 2 rows |
| [dbt_shopify](https://github.com/fivetran/dbt_shopify/commit/927fc4c0cc86cb18e624cb8b2cad8e918ede16c1) | Shopify inventory rows vanished for products without media | 5 rows | 5 rows |

A number of rows means that `sin` shows a difference, on so many rows in all tables together. That is not the smallest number possible: `sin` takes few steps, and one step
of an ordinary day can have three tables.

The first try was made on 27 December 2026 with a binary that nobody had tried on any of these (SHA-256 `70ea1b33…`): 14 different, 6 the same, 6 not checked. The machine was
busy, and `sin` gives a model about ten seconds. On an idle machine the same binary finds 17, calls 4 the same and does not check 5. Then we looked at what it had missed and repaired it:
values taken from inside a JSON text or a list, rows that need four conditions at the same time, and two statements that took DuckDB more than a minute.
So the right column shows only that `sin` has learned.

The queries are not in this repository. They are shortened copies of code under several licences, and of some without any.
