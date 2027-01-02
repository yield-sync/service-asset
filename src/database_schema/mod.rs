mod migration;
mod seed;

use sqlx::mysql::{ MySqlConnectOptions, MySqlConnection };
use sqlx::{ ConnectOptions, Connection, MySqlPool };


/**
* Creates the database named in the URL if it doesn't exist yet. Connects through information_schema first, since the
* named database can't be connected to before it exists.
*/
pub async fn create_database(options: &MySqlConnectOptions) -> Result<(), Box<dyn std::error::Error>>
{
	let name: &str = options.get_database().ok_or("Database URL has no database name")?;

	let mut connection: MySqlConnection = options.clone().database("information_schema").connect().await?;

	sqlx::query(&format!("CREATE DATABASE IF NOT EXISTS `{}`", name.replace('`', "``"))).execute(
		&mut connection
	).await?;

	connection.close().await?;

	Ok(())
}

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

		// Renaming an industry has to carry its assets along. The old key's name varies, so it is looked up.
		if *name == "0008_prefix_defi_industries"
		{
			let (constraint,): (String,) = sqlx::query_as(
				r#"
					SELECT CAST(constraint_name AS CHAR)
					FROM information_schema.key_column_usage
					WHERE table_schema = DATABASE() AND table_name = 'asset' AND column_name = 'industry'
						AND referenced_table_name = 'industry'
				"#
			).fetch_one(
				db
			).await?;

			sqlx::query(
				&format!(
					"ALTER TABLE asset DROP FOREIGN KEY `{}`, ADD CONSTRAINT asset_industry_follows_renames \
					FOREIGN KEY (industry) REFERENCES industry(industry) ON DELETE CASCADE ON UPDATE CASCADE",
					constraint,
				)
			).execute(
				db
			).await?;
		}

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


/**
* DB tests need APP__DATABASE__URL pointing at a MySQL server whose user can create databases. Run with:
* cargo test -- --ignored --test-threads=1
*/
#[cfg(test)]
mod tests
{
	use super::*;


	#[tokio::test]
	#[ignore]
	async fn old_crypto_sectors_are_deleted_without_losing_assets()
	{
		dotenvy::dotenv().ok();

		let db: MySqlPool = MySqlPool::connect(&std::env::var("APP__DATABASE__URL").unwrap()).await.unwrap();

		prepare(&db).await.unwrap();

		sqlx::query("INSERT IGNORE INTO sector (sector) VALUES ('Oracle')").execute(&db).await.unwrap();
		sqlx::query(
			"INSERT INTO asset (name, type, sector, industry) VALUES ('Old Sector Test', 'cryptocurrency', 'Oracle', 'Other')"
		).execute(
			&db
		).await.unwrap();

		let (_, statements) = migration::MIGRATIONS.iter().find(
			|(name, _)| *name == "0005_delete_old_crypto_sectors"
		).unwrap();

		for statement in statements.iter()
		{
			sqlx::query(statement).execute(&db).await.unwrap();
		}

		let row: (String, String) = sqlx::query_as(
			"SELECT sector, industry FROM asset WHERE name = 'Old Sector Test'"
		).fetch_one(
			&db
		).await.unwrap();

		sqlx::query("DELETE FROM asset WHERE name = 'Old Sector Test'").execute(&db).await.unwrap();

		let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM sector WHERE sector = 'Oracle'").fetch_one(
			&db
		).await.unwrap();

		assert_eq!(row, ("DeFi".to_string(), "Oracle".to_string()));
		assert_eq!(count, 0);
	}

	#[tokio::test]
	#[ignore]
	async fn crypto_sectors_are_merged_into_defi()
	{
		dotenvy::dotenv().ok();

		let db: MySqlPool = MySqlPool::connect(&std::env::var("APP__DATABASE__URL").unwrap()).await.unwrap();

		prepare(&db).await.unwrap();

		sqlx::query("DELETE FROM asset WHERE name LIKE 'Defi Merge Test%'").execute(&db).await.unwrap();

		// 0005 deletes this one, so put it back for this test
		sqlx::query("INSERT IGNORE INTO sector (sector) VALUES ('Layer 1')").execute(&db).await.unwrap();

		sqlx::query(
			r#"
				INSERT INTO asset (name, type, sector, industry)
				VALUES
					('Defi Merge Test A', 'cryptocurrency', 'Layer 1', 'Other'),
					('Defi Merge Test B', 'cryptocurrency', 'Other', 'DeFi - Stablecoin'),
					('Defi Merge Test C', 'security', 'Other', 'Other')
			"#
		).execute(
			&db
		).await.unwrap();

		let (_, statements) = migration::MIGRATIONS.iter().find(
			|(name, _)| *name == "0004_merge_crypto_sectors_into_defi"
		).unwrap();

		for statement in statements.iter()
		{
			sqlx::query(statement).execute(&db).await.unwrap();
		}

		let rows: Vec<(String, String)> = sqlx::query_as(
			"SELECT sector, industry FROM asset WHERE name LIKE 'Defi Merge Test%' ORDER BY name"
		).fetch_all(
			&db
		).await.unwrap();

		sqlx::query("DELETE FROM asset WHERE name LIKE 'Defi Merge Test%'").execute(&db).await.unwrap();
		sqlx::query("DELETE FROM sector WHERE sector = 'Layer 1'").execute(&db).await.unwrap();

		let expected: [(&str, &str); 3] = [("DeFi", "Layer 1"), ("DeFi", "DeFi - Stablecoin"), ("Other", "Other")];

		assert_eq!(rows.iter().map(|(s, i)| (s.as_str(), i.as_str())).collect::<Vec<_>>(), expected);
	}

	#[tokio::test]
	#[ignore]
	async fn industries_have_no_sector()
	{
		dotenvy::dotenv().ok();

		let db: MySqlPool = MySqlPool::connect(&std::env::var("APP__DATABASE__URL").unwrap()).await.unwrap();

		prepare(&db).await.unwrap();

		let (count,): (i64,) = sqlx::query_as(
			r#"
				SELECT COUNT(*)
				FROM information_schema.columns
				WHERE table_schema = DATABASE() AND table_name = 'industry' AND column_name = 'sector'
			"#
		).fetch_one(
			&db
		).await.unwrap();

		assert_eq!(count, 0);
	}

	#[tokio::test]
	#[ignore]
	async fn create_database_creates_a_missing_database()
	{
		dotenvy::dotenv().ok();

		let name: &str = "service_asset_create_database_test";

		let url: String = std::env::var("APP__DATABASE__URL").unwrap();

		let options: MySqlConnectOptions = url.parse::<MySqlConnectOptions>().unwrap().database(name);

		let mut connection: MySqlConnection = options.clone().database("information_schema").connect().await.unwrap();

		sqlx::query(&format!("DROP DATABASE IF EXISTS {}", name)).execute(&mut connection).await.unwrap();

		create_database(&options).await.unwrap();

		// Running it again on a database that exists changes nothing
		create_database(&options).await.unwrap();

		let (count,): (i64,) = sqlx::query_as(
			"SELECT COUNT(*) FROM information_schema.schemata WHERE schema_name = ?"
		).bind(
			name
		).fetch_one(
			&mut connection
		).await.unwrap();

		sqlx::query(&format!("DROP DATABASE {}", name)).execute(&mut connection).await.unwrap();

		assert_eq!(count, 1);
	}
}
