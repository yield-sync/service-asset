mod migration;
mod seed;

use sqlx::MySqlPool;


/**
* Creates this service's tables (migrations run once each), seeds sectors and industries, and links existing security
* and cryptocurrency assets to their CIK / CoinGecko id.
*/
pub async fn prepare(db: &MySqlPool) -> Result<(), Box<dyn std::error::Error>>
{
	sqlx::query(
		r#"
			CREATE TABLE IF NOT EXISTS service_asset_schema_migration (
				name VARCHAR(255) NOT NULL PRIMARY KEY,
				applied_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP
			)
		"#
	).execute(
		db
	).await?;

	let applied: Vec<(String,)> = sqlx::query_as("SELECT name FROM service_asset_schema_migration").fetch_all(
		db
	).await?;

	for (name, statements) in migration::MIGRATIONS
	{
		if applied.iter().any(|(applied_name,)| applied_name == name)
		{
			continue;
		}

		println!("Applying migration {}..", name);

		for statement in statements.iter()
		{
			sqlx::query(statement).execute(db).await.map_err(|e| format!("Migration {} failed: {}", name, e))?;
		}

		sqlx::query("INSERT INTO service_asset_schema_migration (name) VALUES (?)").bind(name).execute(db).await?;
	}

	for statement in seed::SEED
	{
		sqlx::query(statement).execute(db).await?;
	}

	// Assets created before this service only link to their CIK through security.asset_id
	let (legacy_link_count,): (i64,) = sqlx::query_as(
		r#"
			SELECT COUNT(*)
			FROM information_schema.columns
			WHERE table_schema = DATABASE() AND table_name = 'security' AND column_name = 'asset_id'
		"#
	).fetch_one(
		db
	).await?;

	if legacy_link_count > 0
	{
		sqlx::query(
			r#"
				UPDATE asset
				INNER JOIN security ON security.asset_id = asset.id
				SET asset.security_cik = security.cik
				WHERE asset.security_cik IS NULL
			"#
		).execute(
			db
		).await?;
	}

	// Same for cryptocurrencies, through cryptocurrency.asset_id
	let (legacy_cryptocurrency_link_count,): (i64,) = sqlx::query_as(
		r#"
			SELECT COUNT(*)
			FROM information_schema.columns
			WHERE table_schema = DATABASE() AND table_name = 'cryptocurrency' AND column_name = 'asset_id'
		"#
	).fetch_one(
		db
	).await?;

	if legacy_cryptocurrency_link_count > 0
	{
		sqlx::query(
			r#"
				UPDATE asset
				INNER JOIN cryptocurrency ON cryptocurrency.asset_id = asset.id
				SET asset.cryptocurrency_coingecko_id = cryptocurrency.coingecko_id
				WHERE asset.cryptocurrency_coingecko_id IS NULL
			"#
		).execute(
			db
		).await?;
	}

	Ok(())
}
