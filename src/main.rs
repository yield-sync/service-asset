mod database;
mod database_schema;

use std::env;

use axum::extract::Path;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::StatusCode;
use axum::routing::get;
use axum::routing::post;
use axum::Json;
use axum::Router;
use dotenvy::dotenv;
use serde::Deserialize;
use serde::Serialize;
use sqlx::MySqlPool;
use tokio::net::TcpListener;

use crate::database::database_connection::DatabaseConnection;


#[derive(Clone)]
struct AppState
{
	db: MySqlPool,

	/// Other services send this as `Authorization: Bearer <key>`
	service_key: String,
}

#[derive(Deserialize)]
struct SecurityAssetRequest
{
	cik: String,
	name: String,

	/// Unknown sectors and industries are stored as "Other"
	sector: String,
	industry: String,
}

#[derive(Deserialize)]
struct CryptocurrencyAssetRequest
{
	coingecko_id: String,
	name: String,

	/// Unknown sectors are stored as "Other", unknown industries as "Decentralized Protocol"
	sector: String,
	industry: String,
}

#[derive(Serialize)]
struct AssetResponse
{
	asset_id: u64,
}

#[derive(Serialize, sqlx::FromRow)]
struct SecurityAsset
{
	cik: String,
	asset_id: i32,
}

/// Most asset ids one batch lookup takes (a portfolio holds at most 150 positions)
const MAX_BATCH_ASSET_IDS: usize = 500;

#[derive(Deserialize)]
struct AssetBatchRequest
{
	asset_ids: Vec<i32>,
}

#[derive(Serialize, sqlx::FromRow)]
struct AssetDetail
{
	asset_id: i32,
	#[serde(rename = "type")]
	asset_type: String,
	name: String,
	sector: String,
	industry: String,

	/// Securities only
	cik: Option<String>,

	/// Cryptocurrencies only
	coingecko_id: Option<String>,

	/// UTC, e.g. "2026-12-20T21:04:00Z"
	updated_at: String,
}

fn authorize(state: &AppState, headers: &HeaderMap) -> Result<(), (StatusCode, String)>
{
	let expected_authorization: String = format!("Bearer {}", state.service_key);

	let authorization: Option<&str> = headers.get("authorization").and_then(|v| v.to_str().ok());

	if authorization != Some(expected_authorization.as_str())
	{
		return Err((StatusCode::UNAUTHORIZED, "Missing or wrong service key".to_string()));
	}

	Ok(())
}

/**
* Creates the asset row for a security, or updates its name, sector and industry if one already exists for that CIK.
* Calling it again with the same CIK returns the same asset id.
*/
async fn put_security_asset(
	State(state): State<AppState>,
	headers: HeaderMap,
	Json(request): Json<SecurityAssetRequest>,
) -> Result<Json<AssetResponse>, (StatusCode, String)>
{
	authorize(&state, &headers)?;

	if request.cik.is_empty() || request.cik.len() > 12 || !request.cik.chars().all(|c| c.is_ascii_digit())
	{
		return Err((StatusCode::BAD_REQUEST, "cik must be 1 to 12 digits".to_string()));
	}

	if request.name.trim().is_empty() || request.name.len() > 255
	{
		return Err((StatusCode::BAD_REQUEST, "name must be 1 to 255 characters".to_string()));
	}

	let result = sqlx::query(
		r#"
			INSERT INTO asset (security_cik, name, type, sector, industry)
			VALUES (
				?,
				?,
				'security',
				COALESCE((SELECT s.sector FROM sector s WHERE s.sector = ?), 'Other'),
				COALESCE((SELECT i.industry FROM industry i WHERE i.industry = ?), 'Other')
			)
			ON DUPLICATE KEY UPDATE
				id = LAST_INSERT_ID(id),
				name = VALUES(name),
				sector = VALUES(sector),
				industry = VALUES(industry)
		"#
	).bind(
		&request.cik
	).bind(
		&request.name
	).bind(
		&request.sector
	).bind(
		&request.industry
	).execute(
		&state.db
	).await.map_err(
		|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to save asset: {}", e))
	)?;

	Ok(Json(AssetResponse { asset_id: result.last_insert_id() }))
}

/**
* Creates the asset row for a cryptocurrency, or updates its name, sector and industry if one already exists for that
* CoinGecko id. Calling it again with the same CoinGecko id returns the same asset id.
*/
async fn put_cryptocurrency_asset(
	State(state): State<AppState>,
	headers: HeaderMap,
	Json(request): Json<CryptocurrencyAssetRequest>,
) -> Result<Json<AssetResponse>, (StatusCode, String)>
{
	authorize(&state, &headers)?;

	if request.coingecko_id.trim().is_empty() || request.coingecko_id.len() > 255
	{
		return Err((StatusCode::BAD_REQUEST, "coingecko_id must be 1 to 255 characters".to_string()));
	}

	if request.name.trim().is_empty() || request.name.len() > 255
	{
		return Err((StatusCode::BAD_REQUEST, "name must be 1 to 255 characters".to_string()));
	}

	let result = sqlx::query(
		r#"
			INSERT INTO asset (cryptocurrency_coingecko_id, name, type, sector, industry)
			VALUES (
				?,
				?,
				'cryptocurrency',
				COALESCE((SELECT s.sector FROM sector s WHERE s.sector = ?), 'Other'),
				COALESCE((SELECT i.industry FROM industry i WHERE i.industry = ?), 'Decentralized Protocol')
			)
			ON DUPLICATE KEY UPDATE
				id = LAST_INSERT_ID(id),
				name = VALUES(name),
				sector = VALUES(sector),
				industry = VALUES(industry)
		"#
	).bind(
		&request.coingecko_id
	).bind(
		&request.name
	).bind(
		&request.sector
	).bind(
		&request.industry
	).execute(
		&state.db
	).await.map_err(
		|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to save asset: {}", e))
	)?;

	Ok(Json(AssetResponse { asset_id: result.last_insert_id() }))
}

/**
* Every security's CIK and asset id, so service-candle can map its tickers in one call.
*/
async fn list_security_assets(
	State(state): State<AppState>,
	headers: HeaderMap,
) -> Result<Json<Vec<SecurityAsset>>, (StatusCode, String)>
{
	authorize(&state, &headers)?;

	let rows: Vec<SecurityAsset> = sqlx::query_as(
		"SELECT security_cik AS cik, id AS asset_id FROM asset WHERE security_cik IS NOT NULL ORDER BY security_cik"
	).fetch_all(
		&state.db
	).await.map_err(
		|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to read assets: {}", e))
	)?;

	Ok(Json(rows))
}

/**
* Looks up the asset id for a security by its CIK. The CIK matches with or without leading zeros ("320193" and
* "0000320193" are the same company). 404 if this service has no asset for it.
*/
async fn get_security_asset(
	State(state): State<AppState>,
	headers: HeaderMap,
	Path(cik): Path<String>,
) -> Result<Json<AssetResponse>, (StatusCode, String)>
{
	authorize(&state, &headers)?;

	if cik.is_empty() || cik.len() > 12 || !cik.chars().all(|c| c.is_ascii_digit())
	{
		return Err((StatusCode::BAD_REQUEST, "cik must be 1 to 12 digits".to_string()));
	}

	let unpadded: &str = match cik.trim_start_matches('0')
	{
		"" => "0",
		trimmed => trimmed,
	};

	let padded: String = format!("{:0>10}", unpadded);

	let row: Option<(i32,)> = sqlx::query_as("SELECT id FROM asset WHERE security_cik IN (?, ?) LIMIT 1").bind(
		unpadded
	).bind(
		&padded
	).fetch_optional(
		&state.db
	).await.map_err(
		|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to read asset: {}", e))
	)?;

	match row
	{
		Some((asset_id,)) => Ok(Json(AssetResponse { asset_id: asset_id as u64 })),
		None => Err((StatusCode::NOT_FOUND, "No asset for that CIK".to_string())),
	}
}

/**
* Checks an asset id exists (service-portfolio, when a position is added by asset id). 404 if it doesn't.
*/
async fn get_asset_by_id(
	State(state): State<AppState>,
	headers: HeaderMap,
	Path(asset_id): Path<i32>,
) -> Result<Json<AssetResponse>, (StatusCode, String)>
{
	authorize(&state, &headers)?;

	let row: Option<(i32,)> = sqlx::query_as("SELECT id FROM asset WHERE id = ?").bind(asset_id).fetch_optional(
		&state.db
	).await.map_err(
		|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to read asset: {}", e))
	)?;

	match row
	{
		Some((asset_id,)) => Ok(Json(AssetResponse { asset_id: asset_id as u64 })),
		None => Err((StatusCode::NOT_FOUND, "No asset with that id".to_string())),
	}
}

/**
* Looks up the asset id for a cryptocurrency by its CoinGecko id. 404 if this service has no asset for it.
*/
async fn get_cryptocurrency_asset(
	State(state): State<AppState>,
	headers: HeaderMap,
	Path(coingecko_id): Path<String>,
) -> Result<Json<AssetResponse>, (StatusCode, String)>
{
	authorize(&state, &headers)?;

	let row: Option<(i32,)> = sqlx::query_as("SELECT id FROM asset WHERE cryptocurrency_coingecko_id = ?").bind(
		coingecko_id
	).fetch_optional(
		&state.db
	).await.map_err(
		|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to read asset: {}", e))
	)?;

	match row
	{
		Some((asset_id,)) => Ok(Json(AssetResponse { asset_id: asset_id as u64 })),
		None => Err((StatusCode::NOT_FOUND, "No asset for that CoinGecko id".to_string())),
	}
}

/**
* Every asset in `asset_ids` with its type, name, sector, industry and its CIK or CoinGecko id, so service-portfolio
* can show a whole portfolio with one call. Ids with no asset are left out. Duplicates come back once.
*/
async fn get_asset_batch(
	State(state): State<AppState>,
	headers: HeaderMap,
	Json(request): Json<AssetBatchRequest>,
) -> Result<Json<Vec<AssetDetail>>, (StatusCode, String)>
{
	authorize(&state, &headers)?;

	if request.asset_ids.len() > MAX_BATCH_ASSET_IDS
	{
		return Err((StatusCode::BAD_REQUEST, format!("At most {} asset_ids per request", MAX_BATCH_ASSET_IDS)));
	}

	if request.asset_ids.is_empty()
	{
		return Ok(Json(Vec::new()));
	}

	let asset_ids: String = serde_json::to_string(&request.asset_ids).map_err(
		|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to encode asset_ids: {}", e))
	)?;

	let rows: Vec<AssetDetail> = sqlx::query_as(
		r#"
			SELECT
				a.id AS asset_id,
				a.type AS asset_type,
				a.name,
				a.sector,
				a.industry,
				a.security_cik AS cik,
				a.cryptocurrency_coingecko_id AS coingecko_id,
				DATE_FORMAT(a.updated_at, '%Y-%m-%dT%H:%i:%sZ') AS updated_at
			FROM asset a
			WHERE a.id IN (
				SELECT requested.id FROM JSON_TABLE(?, '$[*]' COLUMNS (id INT PATH '$')) AS requested
			)
			ORDER BY a.id
		"#
	).bind(
		asset_ids
	).fetch_all(
		&state.db
	).await.map_err(
		|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to read assets: {}", e))
	)?;

	Ok(Json(rows))
}

/**
* Deletes a cryptocurrency's asset row (service-cryptocurrency, when an admin removes a coin). The database cascades it
* to the cryptocurrency row and to every position holding it. 404 if there is no asset for that CoinGecko id.
*/
async fn delete_cryptocurrency_asset(
	State(state): State<AppState>,
	headers: HeaderMap,
	Path(coingecko_id): Path<String>,
) -> Result<StatusCode, (StatusCode, String)>
{
	authorize(&state, &headers)?;

	let result = sqlx::query("DELETE FROM asset WHERE cryptocurrency_coingecko_id = ?").bind(coingecko_id).execute(
		&state.db
	).await.map_err(
		|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to delete asset: {}", e))
	)?;

	if result.rows_affected() == 0
	{
		return Err((StatusCode::NOT_FOUND, "No asset for that CoinGecko id".to_string()));
	}

	Ok(StatusCode::NO_CONTENT)
}

/**
* Every sector name, alphabetically (server's `/api/sector`).
*/
async fn list_sectors(
	State(state): State<AppState>,
	headers: HeaderMap,
) -> Result<Json<Vec<String>>, (StatusCode, String)>
{
	authorize(&state, &headers)?;

	let rows: Vec<(String,)> = sqlx::query_as("SELECT sector FROM sector ORDER BY sector").fetch_all(
		&state.db
	).await.map_err(
		|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to read sectors: {}", e))
	)?;

	Ok(Json(rows.into_iter().map(|(sector,)| sector).collect()))
}

/**
* Every industry name, alphabetically (server's `/api/industry`).
*/
async fn list_industries(
	State(state): State<AppState>,
	headers: HeaderMap,
) -> Result<Json<Vec<String>>, (StatusCode, String)>
{
	authorize(&state, &headers)?;

	let rows: Vec<(String,)> = sqlx::query_as("SELECT industry FROM industry ORDER BY industry").fetch_all(
		&state.db
	).await.map_err(
		|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("Failed to read industries: {}", e))
	)?;

	Ok(Json(rows.into_iter().map(|(industry,)| industry).collect()))
}

fn app(state: AppState) -> Router
{
	Router::new().route("/health", get(|| async { "ok" })).route(
		"/asset/security",
		get(list_security_assets).post(put_security_asset),
	).route(
		"/asset/cryptocurrency",
		post(put_cryptocurrency_asset),
	).route(
		"/asset/batch",
		post(get_asset_batch),
	).route(
		"/asset/security/:cik",
		get(get_security_asset),
	).route(
		"/asset/cryptocurrency/:coingecko_id",
		get(get_cryptocurrency_asset).delete(delete_cryptocurrency_asset),
	).route(
		"/sector",
		get(list_sectors),
	).route(
		"/industry",
		get(list_industries),
	).route(
		"/asset/:asset_id",
		get(get_asset_by_id),
	).with_state(
		state
	)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>>
{
	dotenv().ok();

	let service_key: String = env::var("APP__SERVICE_KEY").map_err(
		|_| "APP__SERVICE_KEY environment variable not set"
	)?;

	let port: String = env::var("PORT").unwrap_or_else(|_| "8080".to_string());

	let db_connection: DatabaseConnection = DatabaseConnection::new().await?;

	// [::] so Railway's private network (IPv6) can reach it; 0.0.0.0 on machines without IPv6
	let listener: TcpListener = match TcpListener::bind(format!("[::]:{}", port)).await
	{
		Ok(listener) => listener,
		Err(_) => TcpListener::bind(format!("0.0.0.0:{}", port)).await?,
	};

	println!("service-asset listening on port {}", port);

	axum::serve(listener, app(AppState { db: db_connection.pool().clone(), service_key })).await?;

	Ok(())
}

#[cfg(test)]
mod tests
{
	use super::*;
	use sqlx::mysql::MySqlPoolOptions;
	use axum::body::Body;
	use axum::http::Request;
	use tower::ServiceExt;


	const KEY: &str = "test-key";

	async fn post_asset(db: &MySqlPool, uri: &str, authorization: Option<&str>, body: &str) -> (StatusCode, String)
	{
		let mut request = Request::builder().method("POST").uri(uri).header(
			"content-type",
			"application/json",
		);

		if let Some(authorization) = authorization
		{
			request = request.header("authorization", authorization);
		}

		let response = app(AppState { db: db.clone(), service_key: KEY.to_string() }).oneshot(
			request.body(Body::from(body.to_string())).unwrap()
		).await.unwrap();

		let status: StatusCode = response.status();

		let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();

		(status, String::from_utf8(bytes.to_vec()).unwrap())
	}

	async fn get_asset(db: &MySqlPool, uri: &str, authorization: Option<&str>) -> (StatusCode, String)
	{
		send(db, "GET", uri, authorization).await
	}

	async fn send(db: &MySqlPool, method: &str, uri: &str, authorization: Option<&str>) -> (StatusCode, String)
	{
		let mut request = Request::builder().method(method).uri(uri);

		if let Some(authorization) = authorization
		{
			request = request.header("authorization", authorization);
		}

		let response = app(AppState { db: db.clone(), service_key: KEY.to_string() }).oneshot(
			request.body(Body::empty()).unwrap()
		).await.unwrap();

		let status: StatusCode = response.status();

		let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap();

		(status, String::from_utf8(bytes.to_vec()).unwrap())
	}

	fn lazy_db() -> MySqlPool
	{
		MySqlPoolOptions::new().connect_lazy("mysql://nobody@127.0.0.1:1/none").unwrap()
	}

	async fn test_db() -> MySqlPool
	{
		dotenv().ok();

		let db: MySqlPool = MySqlPool::connect(&env::var("APP__DATABASE__URL").unwrap()).await.unwrap();

		database_schema::prepare(&db).await.unwrap();

		db
	}

	fn asset_id_of(body: &str) -> u64
	{
		serde_json::from_str::<serde_json::Value>(body).unwrap()["asset_id"].as_u64().unwrap()
	}

	#[tokio::test]
	async fn rejects_missing_or_wrong_key()
	{
		let body: &str = r#"{"cik":"320193","name":"Apple","sector":"Technology","industry":"Consumer Electronics"}"#;

		assert_eq!(post_asset(&lazy_db(), "/asset/security", None, body).await.0, StatusCode::UNAUTHORIZED);
		assert_eq!(
			post_asset(&lazy_db(), "/asset/security", Some("Bearer wrong"), body).await.0,
			StatusCode::UNAUTHORIZED,
		);

		let body: &str = r#"{"coingecko_id":"bitcoin","name":"Bitcoin","sector":"Layer 1","industry":"Other"}"#;

		assert_eq!(post_asset(&lazy_db(), "/asset/cryptocurrency", None, body).await.0, StatusCode::UNAUTHORIZED);
		assert_eq!(get_asset(&lazy_db(), "/asset/security/320193", None).await.0, StatusCode::UNAUTHORIZED);
		assert_eq!(get_asset(&lazy_db(), "/asset/security", None).await.0, StatusCode::UNAUTHORIZED);
		assert_eq!(get_asset(&lazy_db(), "/asset/cryptocurrency/bitcoin", None).await.0, StatusCode::UNAUTHORIZED);
		assert_eq!(
			send(&lazy_db(), "DELETE", "/asset/cryptocurrency/bitcoin", None).await.0,
			StatusCode::UNAUTHORIZED,
		);
		assert_eq!(get_asset(&lazy_db(), "/sector", None).await.0, StatusCode::UNAUTHORIZED);
		assert_eq!(
			post_asset(&lazy_db(), "/asset/batch", None, r#"{"asset_ids":[1]}"#).await.0,
			StatusCode::UNAUTHORIZED,
		);
	}

	#[tokio::test]
	async fn batch_rejects_too_many_ids_and_answers_empty_without_the_database()
	{
		let authorization: String = format!("Bearer {}", KEY);

		let too_many: String = format!("{{\"asset_ids\":{:?}}}", (1..=501).collect::<Vec<i32>>());

		assert_eq!(
			post_asset(&lazy_db(), "/asset/batch", Some(&authorization), &too_many).await.0,
			StatusCode::BAD_REQUEST,
		);

		let (status, body) = post_asset(&lazy_db(), "/asset/batch", Some(&authorization), r#"{"asset_ids":[]}"#).await;

		assert_eq!(status, StatusCode::OK);
		assert_eq!(body, "[]");
	}

	#[tokio::test]
	#[ignore]
	async fn batch_returns_details_for_known_ids_only()
	{
		let db: MySqlPool = test_db().await;
		let authorization: String = format!("Bearer {}", KEY);

		sqlx::query("DELETE FROM asset WHERE security_cik = '9999997'").execute(&db).await.unwrap();
		sqlx::query("DELETE FROM asset WHERE cryptocurrency_coingecko_id = 'batch-coin'").execute(&db).await.unwrap();

		let (_, body) = post_asset(
			&db,
			"/asset/security",
			Some(&authorization),
			r#"{"cik":"9999997","name":"Batch Corp","sector":"Technology","industry":"Semiconductors"}"#,
		).await;

		let security_asset_id: u64 = asset_id_of(&body);

		let (_, body) = post_asset(
			&db,
			"/asset/cryptocurrency",
			Some(&authorization),
			r#"{"coingecko_id":"batch-coin","name":"Batch Coin","sector":"Layer 1","industry":"Other"}"#,
		).await;

		let cryptocurrency_asset_id: u64 = asset_id_of(&body);

		let request: String = format!(
			"{{\"asset_ids\":[{}, {}, {}, 2000000000]}}",
			security_asset_id,
			cryptocurrency_asset_id,
			security_asset_id,
		);

		let (status, body) = post_asset(&db, "/asset/batch", Some(&authorization), &request).await;

		assert_eq!(status, StatusCode::OK, "{}", body);

		let rows: Vec<serde_json::Value> = serde_json::from_str(&body).unwrap();

		assert_eq!(rows.len(), 2, "a duplicate id comes back once and an unknown id is left out: {}", body);

		let security: &serde_json::Value = rows.iter().find(
			|row| row["asset_id"].as_u64() == Some(security_asset_id)
		).unwrap();

		assert_eq!(security["type"], "security");
		assert_eq!(security["name"], "Batch Corp");
		assert_eq!(security["sector"], "Technology");
		assert_eq!(security["industry"], "Semiconductors");
		assert_eq!(security["cik"], "9999997");
		assert!(security["coingecko_id"].is_null());

		let cryptocurrency: &serde_json::Value = rows.iter().find(
			|row| row["asset_id"].as_u64() == Some(cryptocurrency_asset_id)
		).unwrap();

		assert_eq!(cryptocurrency["type"], "cryptocurrency");
		assert_eq!(cryptocurrency["name"], "Batch Coin");
		assert_eq!(cryptocurrency["coingecko_id"], "batch-coin");
		assert!(cryptocurrency["cik"].is_null());

		let updated_at: &str = cryptocurrency["updated_at"].as_str().unwrap();

		assert!(
			updated_at.len() == 20 && updated_at.ends_with('Z') && updated_at.as_bytes()[10] == b'T',
			"updated_at is a UTC timestamp like 2026-12-20T21:04:00Z: {}",
			updated_at,
		);

		sqlx::query("DELETE FROM asset WHERE security_cik = '9999997'").execute(&db).await.unwrap();
		sqlx::query("DELETE FROM asset WHERE cryptocurrency_coingecko_id = 'batch-coin'").execute(&db).await.unwrap();
	}

	#[tokio::test]
	#[ignore]
	async fn delete_cryptocurrency_removes_its_asset_or_answers_404()
	{
		let db: MySqlPool = test_db().await;
		let authorization: String = format!("Bearer {}", KEY);

		sqlx::query("DELETE FROM asset WHERE cryptocurrency_coingecko_id = 'delete-coin'").execute(&db).await.unwrap();

		post_asset(
			&db,
			"/asset/cryptocurrency",
			Some(&authorization),
			r#"{"coingecko_id":"delete-coin","name":"Delete Coin","sector":"Other","industry":"Other"}"#,
		).await;

		let (status, body) = send(&db, "DELETE", "/asset/cryptocurrency/delete-coin", Some(&authorization)).await;

		assert_eq!(status, StatusCode::NO_CONTENT, "{}", body);
		assert_eq!(
			get_asset(&db, "/asset/cryptocurrency/delete-coin", Some(&authorization)).await.0,
			StatusCode::NOT_FOUND,
			"the asset is gone",
		);
		assert_eq!(
			send(&db, "DELETE", "/asset/cryptocurrency/delete-coin", Some(&authorization)).await.0,
			StatusCode::NOT_FOUND,
			"deleting it again answers 404",
		);
	}

	#[tokio::test]
	#[ignore]
	async fn sectors_are_listed_alphabetically()
	{
		let db: MySqlPool = test_db().await;

		let (status, body) = get_asset(&db, "/sector", Some(&format!("Bearer {}", KEY))).await;

		assert_eq!(status, StatusCode::OK, "{}", body);

		let sectors: Vec<String> = serde_json::from_str(&body).unwrap();
		let mut sorted: Vec<String> = sectors.clone();

		// MySQL sorts without case, so "DeFi" comes after "Decentralized Exchange"
		sorted.sort_by_key(|sector| sector.to_lowercase());

		assert!(sectors.contains(&"Technology".to_string()) && sectors.contains(&"Other".to_string()), "{}", body);
		assert_eq!(sectors, sorted);
	}

	#[tokio::test]
	#[ignore]
	async fn industries_are_listed()
	{
		let db: MySqlPool = test_db().await;

		let (status, body) = get_asset(&db, "/industry", Some(&format!("Bearer {}", KEY))).await;

		assert_eq!(status, StatusCode::OK, "{}", body);

		let industries: Vec<String> = serde_json::from_str(&body).unwrap();

		assert!(industries.contains(&"Consumer Electronics".to_string()), "{}", body);
		assert!(industries.contains(&"Layer 1".to_string()), "{}", body);

		assert_eq!(get_asset(&db, "/industry", None).await.0, StatusCode::UNAUTHORIZED);
	}

	#[tokio::test]
	async fn rejects_bad_cik_and_name()
	{
		let authorization: String = format!("Bearer {}", KEY);

		for body in [
			r#"{"cik":"","name":"A","sector":"Other","industry":"Other"}"#,
			r#"{"cik":"12a4","name":"A","sector":"Other","industry":"Other"}"#,
			r#"{"cik":"1234567890123","name":"A","sector":"Other","industry":"Other"}"#,
			r#"{"cik":"1234","name":"  ","sector":"Other","industry":"Other"}"#,
		]
		{
			assert_eq!(
				post_asset(&lazy_db(), "/asset/security", Some(&authorization), body).await.0,
				StatusCode::BAD_REQUEST,
				"{}",
				body,
			);
		}

		for body in [
			r#"{"coingecko_id":" ","name":"A","sector":"Other","industry":"Other"}"#,
			r#"{"coingecko_id":"bitcoin","name":"","sector":"Other","industry":"Other"}"#,
		]
		{
			assert_eq!(
				post_asset(&lazy_db(), "/asset/cryptocurrency", Some(&authorization), body).await.0,
				StatusCode::BAD_REQUEST,
				"{}",
				body,
			);
		}
	}

	/**
	* DB tests need APP__DATABASE__URL pointing at a scratch database. Run with:
	* cargo test -- --ignored --test-threads=1
	*/
	#[tokio::test]
	#[ignore]
	async fn same_cik_returns_same_asset_and_updates_it()
	{
		let db: MySqlPool = test_db().await;
		let authorization: String = format!("Bearer {}", KEY);

		sqlx::query("DELETE FROM asset WHERE security_cik = '9999990'").execute(&db).await.unwrap();

		let (status, body) = post_asset(
			&db,
			"/asset/security",
			Some(&authorization),
			r#"{"cik":"9999990","name":"Test Corp","sector":"Technology","industry":"Consumer Electronics"}"#,
		).await;

		assert_eq!(status, StatusCode::OK, "{}", body);

		let first_id: u64 = asset_id_of(&body);

		let (status, body) = post_asset(
			&db,
			"/asset/security",
			Some(&authorization),
			r#"{"cik":"9999990","name":"Test Corp 2","sector":"Energy","industry":"Not A Real Industry"}"#,
		).await;

		assert_eq!(status, StatusCode::OK, "{}", body);
		assert_eq!(asset_id_of(&body), first_id, "same CIK must map to the same asset");

		let (count, name, sector, industry, asset_type): (i64, String, String, String, String) = sqlx::query_as(
			r#"
				SELECT COUNT(*), MAX(name), MAX(sector), MAX(industry), MAX(type)
				FROM asset
				WHERE security_cik = '9999990'
			"#
		).fetch_one(
			&db
		).await.unwrap();

		assert_eq!(count, 1);
		assert_eq!(name, "Test Corp 2");
		assert_eq!(sector, "Energy");
		assert_eq!(industry, "Other", "unknown industry falls back to Other");
		assert_eq!(asset_type, "security");

		sqlx::query("DELETE FROM asset WHERE security_cik = '9999990'").execute(&db).await.unwrap();
	}

	#[tokio::test]
	#[ignore]
	async fn prepare_links_existing_security_assets()
	{
		let db: MySqlPool = test_db().await;

		sqlx::query(
			"CREATE TABLE IF NOT EXISTS security (asset_id INT NOT NULL, cik VARCHAR(12) NOT NULL PRIMARY KEY)"
		).execute(
			&db
		).await.unwrap();

		sqlx::query("DELETE FROM security WHERE cik = '9999991'").execute(&db).await.unwrap();

		let result = sqlx::query(
			"INSERT INTO asset (name, type, sector, industry) VALUES ('Legacy Corp', 'security', 'Other', 'Other')"
		).execute(
			&db
		).await.unwrap();

		let legacy_id: u64 = result.last_insert_id();

		sqlx::query("INSERT INTO security (asset_id, cik) VALUES (?, '9999991')").bind(legacy_id).execute(
			&db
		).await.unwrap();

		database_schema::prepare(&db).await.unwrap();

		let (security_cik,): (Option<String>,) = sqlx::query_as("SELECT security_cik FROM asset WHERE id = ?").bind(
			legacy_id
		).fetch_one(
			&db
		).await.unwrap();

		assert_eq!(security_cik.as_deref(), Some("9999991"));

		let (status, body) = post_asset(
			&db,
			"/asset/security",
			Some(&format!("Bearer {}", KEY)),
			r#"{"cik":"9999991","name":"Legacy Corp","sector":"Other","industry":"Other"}"#,
		).await;

		assert_eq!(status, StatusCode::OK, "{}", body);
		assert_eq!(asset_id_of(&body), legacy_id, "a linked legacy asset is reused, not duplicated");

		sqlx::query("DELETE FROM security WHERE cik = '9999991'").execute(&db).await.unwrap();
		sqlx::query("DELETE FROM asset WHERE id = ?").bind(legacy_id).execute(&db).await.unwrap();
	}

	#[tokio::test]
	#[ignore]
	async fn same_coingecko_id_returns_same_asset_and_updates_it()
	{
		let db: MySqlPool = test_db().await;
		let authorization: String = format!("Bearer {}", KEY);

		sqlx::query("DELETE FROM asset WHERE cryptocurrency_coingecko_id = 'test-coin'").execute(&db).await.unwrap();

		let (status, body) = post_asset(
			&db,
			"/asset/cryptocurrency",
			Some(&authorization),
			r#"{"coingecko_id":"test-coin","name":"Test Coin","sector":"Layer 1","industry":"Stablecoin"}"#,
		).await;

		assert_eq!(status, StatusCode::OK, "{}", body);

		let first_id: u64 = asset_id_of(&body);

		let (status, body) = post_asset(
			&db,
			"/asset/cryptocurrency",
			Some(&authorization),
			r#"{"coingecko_id":"test-coin","name":"Test Coin 2","sector":"Not A Sector","industry":"Not An Industry"}"#,
		).await;

		assert_eq!(status, StatusCode::OK, "{}", body);
		assert_eq!(asset_id_of(&body), first_id, "same CoinGecko id must map to the same asset");

		let (count, name, sector, industry, asset_type): (i64, String, String, String, String) = sqlx::query_as(
			r#"
				SELECT COUNT(*), MAX(name), MAX(sector), MAX(industry), MAX(type)
				FROM asset
				WHERE cryptocurrency_coingecko_id = 'test-coin'
			"#
		).fetch_one(
			&db
		).await.unwrap();

		assert_eq!(count, 1);
		assert_eq!(name, "Test Coin 2");
		assert_eq!(sector, "Other", "unknown sector falls back to Other");
		assert_eq!(industry, "Decentralized Protocol", "unknown industry falls back to Decentralized Protocol");
		assert_eq!(asset_type, "cryptocurrency");

		sqlx::query("DELETE FROM asset WHERE cryptocurrency_coingecko_id = 'test-coin'").execute(&db).await.unwrap();
	}

	#[tokio::test]
	#[ignore]
	async fn prepare_links_existing_cryptocurrency_assets()
	{
		let db: MySqlPool = test_db().await;

		sqlx::query(
			"CREATE TABLE IF NOT EXISTS cryptocurrency (asset_id INT NOT NULL, coingecko_id VARCHAR(255) PRIMARY KEY)"
		).execute(
			&db
		).await.unwrap();

		sqlx::query("DELETE FROM cryptocurrency WHERE coingecko_id = 'legacy-coin'").execute(&db).await.unwrap();

		let result = sqlx::query(
			r#"
				INSERT INTO asset (name, type, sector, industry)
				VALUES ('Legacy Coin', 'cryptocurrency', 'Other', 'Other')
			"#
		).execute(
			&db
		).await.unwrap();

		let legacy_id: u64 = result.last_insert_id();

		sqlx::query("INSERT INTO cryptocurrency (asset_id, coingecko_id) VALUES (?, 'legacy-coin')").bind(
			legacy_id
		).execute(
			&db
		).await.unwrap();

		database_schema::prepare(&db).await.unwrap();

		let (status, body) = post_asset(
			&db,
			"/asset/cryptocurrency",
			Some(&format!("Bearer {}", KEY)),
			r#"{"coingecko_id":"legacy-coin","name":"Legacy Coin","sector":"Other","industry":"Other"}"#,
		).await;

		assert_eq!(status, StatusCode::OK, "{}", body);
		assert_eq!(asset_id_of(&body), legacy_id, "a linked legacy asset is reused, not duplicated");

		sqlx::query("DELETE FROM cryptocurrency WHERE coingecko_id = 'legacy-coin'").execute(&db).await.unwrap();
		sqlx::query("DELETE FROM asset WHERE id = ?").bind(legacy_id).execute(&db).await.unwrap();
	}

	#[tokio::test]
	async fn rejects_bad_lookup_input()
	{
		let authorization: String = format!("Bearer {}", KEY);

		assert_eq!(get_asset(&lazy_db(), "/asset/1", None).await.0, StatusCode::UNAUTHORIZED);
		assert_eq!(get_asset(&lazy_db(), "/asset/abc", Some(&authorization)).await.0, StatusCode::BAD_REQUEST);
		assert_eq!(
			get_asset(&lazy_db(), "/asset/security/12a4", Some(&authorization)).await.0,
			StatusCode::BAD_REQUEST,
		);
	}

	#[tokio::test]
	#[ignore]
	async fn lookup_by_cik_ignores_leading_zeros()
	{
		let db: MySqlPool = test_db().await;
		let authorization: String = format!("Bearer {}", KEY);

		sqlx::query("DELETE FROM asset WHERE security_cik IN ('9999994', '0009999995')").execute(&db).await.unwrap();

		let (_, body) = post_asset(
			&db,
			"/asset/security",
			Some(&authorization),
			r#"{"cik":"9999994","name":"Unpadded Corp","sector":"Other","industry":"Other"}"#,
		).await;

		let unpadded_id: u64 = asset_id_of(&body);

		let (_, body) = post_asset(
			&db,
			"/asset/security",
			Some(&authorization),
			r#"{"cik":"0009999995","name":"Padded Corp","sector":"Other","industry":"Other"}"#,
		).await;

		let padded_id: u64 = asset_id_of(&body);

		let (status, body) = get_asset(&db, "/asset/security/0009999994", Some(&authorization)).await;

		assert_eq!(status, StatusCode::OK);
		assert_eq!(asset_id_of(&body), unpadded_id);

		let (status, body) = get_asset(&db, "/asset/security/9999995", Some(&authorization)).await;

		assert_eq!(status, StatusCode::OK);
		assert_eq!(asset_id_of(&body), padded_id);

		sqlx::query("DELETE FROM asset WHERE security_cik IN ('9999994', '0009999995')").execute(&db).await.unwrap();
	}

	#[tokio::test]
	#[ignore]
	async fn lookup_by_asset_id_returns_it_or_404()
	{
		let db: MySqlPool = test_db().await;
		let authorization: String = format!("Bearer {}", KEY);

		sqlx::query("DELETE FROM asset WHERE security_cik = '9999996'").execute(&db).await.unwrap();

		let (_, body) = post_asset(
			&db,
			"/asset/security",
			Some(&authorization),
			r#"{"cik":"9999996","name":"Id Lookup Corp","sector":"Other","industry":"Other"}"#,
		).await;

		let asset_id: u64 = asset_id_of(&body);

		let (status, body) = get_asset(&db, &format!("/asset/{}", asset_id), Some(&authorization)).await;

		assert_eq!(status, StatusCode::OK);
		assert_eq!(asset_id_of(&body), asset_id);
		assert_eq!(get_asset(&db, "/asset/2000000000", Some(&authorization)).await.0, StatusCode::NOT_FOUND);

		// The fixed routes still win over /asset/:id
		assert_eq!(get_asset(&db, "/asset/security", Some(&authorization)).await.0, StatusCode::OK);

		sqlx::query("DELETE FROM asset WHERE security_cik = '9999996'").execute(&db).await.unwrap();
	}

	#[tokio::test]
	#[ignore]
	async fn lookup_returns_asset_id_or_404()
	{
		let db: MySqlPool = test_db().await;
		let authorization: String = format!("Bearer {}", KEY);

		sqlx::query("DELETE FROM asset WHERE security_cik = '9999992'").execute(&db).await.unwrap();
		sqlx::query("DELETE FROM asset WHERE cryptocurrency_coingecko_id = 'lookup-coin'").execute(&db).await.unwrap();

		let (_, body) = post_asset(
			&db,
			"/asset/security",
			Some(&authorization),
			r#"{"cik":"9999992","name":"Lookup Corp","sector":"Technology","industry":"Other"}"#,
		).await;

		let security_asset_id: u64 = asset_id_of(&body);

		let (_, body) = post_asset(
			&db,
			"/asset/cryptocurrency",
			Some(&authorization),
			r#"{"coingecko_id":"lookup-coin","name":"Lookup Coin","sector":"Other","industry":"Other"}"#,
		).await;

		let cryptocurrency_asset_id: u64 = asset_id_of(&body);

		let (status, body) = get_asset(&db, "/asset/security/9999992", Some(&authorization)).await;

		assert_eq!(status, StatusCode::OK, "{}", body);
		assert_eq!(asset_id_of(&body), security_asset_id);

		let (status, body) = get_asset(&db, "/asset/cryptocurrency/lookup-coin", Some(&authorization)).await;

		assert_eq!(status, StatusCode::OK, "{}", body);
		assert_eq!(asset_id_of(&body), cryptocurrency_asset_id);

		assert_eq!(get_asset(&db, "/asset/security/9999993", Some(&authorization)).await.0, StatusCode::NOT_FOUND);

		let (status, body) = get_asset(&db, "/asset/security", Some(&authorization)).await;

		assert_eq!(status, StatusCode::OK, "{}", body);

		let list: serde_json::Value = serde_json::from_str(&body).unwrap();

		assert!(
			list.as_array().unwrap().iter().any(
				|row| row["cik"] == "9999992" && row["asset_id"].as_u64() == Some(security_asset_id)
			),
			"the list includes the security just created",
		);
		assert!(
			list.as_array().unwrap().iter().all(|row| row["cik"] != "lookup-coin"),
			"coins aren't in the security list",
		);
		assert_eq!(
			get_asset(&db, "/asset/cryptocurrency/no-such-coin", Some(&authorization)).await.0,
			StatusCode::NOT_FOUND,
		);

		sqlx::query("DELETE FROM asset WHERE security_cik = '9999992'").execute(&db).await.unwrap();
		sqlx::query("DELETE FROM asset WHERE cryptocurrency_coingecko_id = 'lookup-coin'").execute(&db).await.unwrap();
	}
}
