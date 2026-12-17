# service-asset

Owns the `asset`, `sector` and `industry` tables in the shared `yield_sync_v1` database. Other services don't write
to these tables; they ask this service instead.

## What it does on start

1. Runs its migrations (`src/schema.rs`) that haven't run yet, recorded in `service_asset_schema_migration`.
   Every statement in `0001_initial_tables` is `IF NOT EXISTS`, so on a database that already has these tables it
   changes nothing.
2. Seeds sectors and industries (`INSERT IGNORE`, so existing rows stay).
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
{ "coingecko_id": "bitcoin", "name": "Bitcoin", "sector": "Layer 1", "industry": "Other" }
```

An unknown sector is stored as `Other`, an unknown industry as `Decentralized Protocol`.

Response: `{ "asset_id": 3 }`

### `GET /asset/security`

Every security's CIK and asset id: `[{ "cik": "320193", "asset_id": 1 }, ...]`. service-candle loads this once per
ticker-map reload instead of asking per stock.

### `GET /asset/security/{cik}` and `GET /asset/cryptocurrency/{coingecko_id}`

Look up an existing asset's id (candle-service uses these). Response: `{ "asset_id": 1 }`, or 404 if there's no asset
for it.

## Configuration

See `.env.example`.

| Variable | Required | |
|---|---|---|
| `APP__DATABASE__URL` | yes | e.g. `mysql://user:password@host:3306/yield_sync_v1` |
| `APP__SERVICE_KEY` | yes | Shared secret other services send as a Bearer token |
| `PORT` | no | Defaults to `8080` |

## Tests

```sh
cargo test
```

The database tests are ignored by default. Point `APP__DATABASE__URL` at a scratch database and run:

```sh
cargo test -- --include-ignored --test-threads=1
```
