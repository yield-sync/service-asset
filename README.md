# service-asset

Owns the `asset`, `sector` and `industry` tables in the shared `yield_sync_v1` database. Other services don't write
to these tables; they ask this service instead.

## Who owns which tables

Every Yield Sync service shares one MySQL 8 database (`yield_sync_v1`). Each service creates and changes only its own
tables, listed here. It can read the others, but never changes them.

| Service | Owns |
|---|---|
| server | `user`, `user_recovery`, `user_verification` |
| service-asset | `asset`, `sector`, `industry` |
| service-security | `security`, `security_profile`, `security_exchange_ticker`, `security_estimated_earnings_and_revenue`, `filing`, the `filing_*` tables, `sec_filing_info`, `sec_submission_file_hash`, and the `v_asset_security`, `v_security_*` and `v_stock` views |
| service-cryptocurrency | `cryptocurrency`, `cryptocurrency_platform`, `query_cryptocurrency` |
| service-portfolio | `portfolio`, `portfolio_allocation_sector`, `position` and its triggers |
| service-candle | `asset_candle` and the `v_candle_*` views |

The code that actually creates each service's tables is its migrations file.

## What it does on start

`database_schema::prepare` (`src/database_schema/mod.rs`):

1. Runs its migrations (`src/database_schema/migration.rs`) that haven't run yet, recorded in
   `service_asset_schema_migration`. Every statement in `0001_initial_tables` is `IF NOT EXISTS`, so on a database
   that already has these tables it changes nothing.
2. Seeds sectors and industries (`src/database_schema/seed.rs`; existing rows stay). Every industry belongs to one
   sector (`industry.sector`), which the seed sets on each start.
3. Links assets created before this service to their CIK (through `security.asset_id`) and their CoinGecko id
   (through `cryptocurrency.asset_id`). Each step stops doing anything once that `asset_id` column is gone.

## API

All requests except `/health` need `Authorization: Bearer <APP__SERVICE_KEY>`.

### `GET /health`

Returns `ok`.

### `POST /asset/security`

Creates the asset row for a security, or updates its name, sector and industry if one already exists for that CIK.
Calling it again with the same CIK returns the same `asset_id`, so it's safe to retry.

```json
{ "cik": "320193", "name": "Apple Inc.", "sector": "Technology", "industry": "Consumer Electronics" }
```

A sector or industry that isn't in the `sector` / `industry` tables is stored as `Other`.

Response: `{ "asset_id": 1 }`

### `POST /asset/cryptocurrency`

Same as above, keyed on the CoinGecko id.

```json
{ "coingecko_id": "bitcoin", "name": "Bitcoin", "sector": "DeFi", "industry": "Other" }
```

An unknown sector is stored as `Other`, an unknown industry as `Decentralized Protocol`.

Response: `{ "asset_id": 3 }`

### `GET /asset/security`

Every security's CIK and asset id: `[{ "cik": "320193", "asset_id": 1 }, ...]`. service-candle loads this once per
ticker-map reload instead of asking per stock.

### `GET /asset/security/{cik}` and `GET /asset/cryptocurrency/{coingecko_id}`

Look up an existing asset's id (service-candle and service-portfolio use these). Response: `{ "asset_id": 1 }`, or 404
if there's no asset for it. The CIK matches with or without leading zeros (`320193` and `0000320193` find the same
asset); a CIK that isn't 1 to 12 digits is a 400.

### `GET /asset/{asset_id}`

Checks an asset id exists (service-portfolio uses it when a position is added by asset id). Response:
`{ "asset_id": 1 }`, or 404.

### `POST /asset/batch`

Looks up many assets at once (service-portfolio uses it to show a portfolio). Body: `{ "asset_ids": [1, 2, 3] }`, at
most 500. Response, one entry per asset found (unknown ids are left out, duplicates come back once):

```json
[
	{ "asset_id": 1, "type": "security", "name": "Apple Inc.", "sector": "Technology", "industry": "Consumer Electronics", "cik": "320193", "coingecko_id": null, "updated_at": "2026-12-20T21:04:00Z" },
	{ "asset_id": 2, "type": "cryptocurrency", "name": "Bitcoin", "sector": "DeFi", "industry": "Other", "cik": null, "coingecko_id": "bitcoin", "updated_at": "2026-12-20T21:04:00Z" }
]
```

`type` says which one it is: a security has a `cik` (ask service-security for its ticker and price), a cryptocurrency
has a `coingecko_id` (ask service-cryptocurrency for its symbol). `updated_at` is when the asset row last changed, in
UTC. 400 if there are more than 500 ids.

### `DELETE /asset/cryptocurrency/{coingecko_id}`

Deletes a cryptocurrency's asset (service-cryptocurrency uses it when an admin removes a coin). The database cascades
it to the `cryptocurrency` row and to every position holding it. 204, or 404 if there's no asset for that CoinGecko id.

### `GET /sector`

Every sector name, alphabetically: `["Basic Materials", "Cash", ...]`. server's `/api/sector` returns this.

### `GET /industry`

Every industry name, alphabetically. server's `/api/industry` returns this.

## Configuration

See `.env.example`.

| Variable | Required | |
|---|---|---|
| `APP__DATABASE__URL` | yes | e.g. `mysql://user:password@host:3306/yield_sync_v1` |
| `APP__SERVICE_KEY` | yes | Shared secret other services send as a Bearer token |
| `PORT` | no | Defaults to `8080` |

On start it creates the database in the URL (e.g. `yield_sync_v1`) if it doesn't exist yet, so the MySQL user needs
`CREATE` permission on it.

## Tests

```sh
cargo test
```

The database tests are ignored by default. Point `APP__DATABASE__URL` at a scratch database and run:

```sh
cargo test -- --include-ignored --test-threads=1
```
