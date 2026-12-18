static M0001_INITIAL_TABLES: &[&str] = &[
	"CREATE TABLE IF NOT EXISTS industry (industry VARCHAR(255) NOT NULL PRIMARY KEY);",
	"CREATE TABLE IF NOT EXISTS sector (sector VARCHAR(255) NOT NULL PRIMARY KEY);",
	r#"
		CREATE TABLE IF NOT EXISTS asset (
			industry VARCHAR(255) NOT NULL,
			FOREIGN KEY (industry) REFERENCES industry(industry) ON DELETE CASCADE,

			sector VARCHAR(255) NOT NULL,
			FOREIGN KEY (sector) REFERENCES sector(sector) ON DELETE CASCADE,

			id INT AUTO_INCREMENT PRIMARY KEY,

			name VARCHAR(255) NOT NULL,
			type VARCHAR(20) NOT NULL CHECK (type IN ('security', 'cryptocurrency')),

			updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
		);
	"#,
];

static M0002_ADD_SECURITY_CIK_TO_ASSET: &[&str] = &[
	r#"
		ALTER TABLE asset
			ADD COLUMN security_cik VARCHAR(12) NULL DEFAULT NULL,
			ADD UNIQUE KEY unique_security_cik (security_cik)
		;
	"#,
];

static M0003_ADD_CRYPTOCURRENCY_COINGECKO_ID_TO_ASSET: &[&str] = &[
	r#"
		ALTER TABLE asset
			ADD COLUMN cryptocurrency_coingecko_id VARCHAR(255) NULL DEFAULT NULL,
			ADD UNIQUE KEY unique_cryptocurrency_coingecko_id (cryptocurrency_coingecko_id)
		;
	"#,
];

/**
* Numbered migrations for the tables this service owns. Each runs once and is recorded in
* service_asset_schema_migration. Never edit one that has been deployed; add a new one instead.
*/
pub static MIGRATIONS: &[(&str, &[&str])] = &[
	("0001_initial_tables", M0001_INITIAL_TABLES),
	("0002_add_security_cik_to_asset", M0002_ADD_SECURITY_CIK_TO_ASSET),
	("0003_add_cryptocurrency_coingecko_id_to_asset", M0003_ADD_CRYPTOCURRENCY_COINGECKO_ID_TO_ASSET),
];
