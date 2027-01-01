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
* One "DeFi" sector for crypto. The old crypto sectors become industries; they're deleted by a later migration, after
* service-portfolio has moved its targets and overrides off them.
*/
static M0004_MERGE_CRYPTO_SECTORS_INTO_DEFI: &[&str] = &[
	"INSERT IGNORE INTO sector (sector) VALUES ('DeFi');",
	r#"
		INSERT IGNORE INTO industry
			(industry)
		VALUES
			('Decentralized Exchange'),
			('Decentralized Exchange Derivatives'),
			('Decentralized Infrastructure'),
			('Decentralized Insurance'),
			('Decentralized Lending'),
			('Decentralized Macro'),
			('Layer Bridge'),
			('Layer 1'),
			('Layer 2'),
			('Liquid Staked Derivatives'),
			('Oracle'),
			('Synthetic Assets')
		;
	"#,
	r#"
		UPDATE asset
		SET industry = sector
		WHERE sector IN (
			'Decentralized Exchange',
			'Decentralized Exchange Derivatives',
			'Decentralized Infrastructure',
			'Decentralized Insurance',
			'Decentralized Lending',
			'Decentralized Macro',
			'Layer Bridge',
			'Layer 1',
			'Layer 2',
			'Liquid Staked Derivatives',
			'Oracle',
			'Synthetic Assets'
		);
	"#,
	r#"
		UPDATE asset
		SET sector = 'DeFi'
		WHERE sector IN (
			'Decentralized Exchange',
			'Decentralized Exchange Derivatives',
			'Decentralized Infrastructure',
			'Decentralized Insurance',
			'Decentralized Lending',
			'Decentralized Macro',
			'Layer Bridge',
			'Layer 1',
			'Layer 2',
			'Liquid Staked Derivatives',
			'Oracle',
			'Synthetic Assets'
		) OR (type = 'cryptocurrency' AND sector = 'Other');
	"#,
];

/**
* Deletes the old crypto sectors. The UPDATE first catches any asset still on one, so none are deleted with it.
*/
static M0005_DELETE_OLD_CRYPTO_SECTORS: &[&str] = &[
	r#"
		UPDATE asset
		SET industry = sector, sector = 'DeFi'
		WHERE sector IN (
			'Decentralized Exchange',
			'Decentralized Exchange Derivatives',
			'Decentralized Infrastructure',
			'Decentralized Insurance',
			'Decentralized Lending',
			'Decentralized Macro',
			'Layer Bridge',
			'Layer 1',
			'Layer 2',
			'Liquid Staked Derivatives',
			'Oracle',
			'Synthetic Assets'
		);
	"#,
	r#"
		DELETE FROM sector
		WHERE sector IN (
			'Decentralized Exchange',
			'Decentralized Exchange Derivatives',
			'Decentralized Infrastructure',
			'Decentralized Insurance',
			'Decentralized Lending',
			'Decentralized Macro',
			'Layer Bridge',
			'Layer 1',
			'Layer 2',
			'Liquid Staked Derivatives',
			'Oracle',
			'Synthetic Assets'
		);
	"#,
];

/**
* Every industry belongs to one sector. Existing rows start as "Other"; the seed then gives each its real sector.
*/
static M0006_ADD_SECTOR_TO_INDUSTRY: &[&str] = &[
	"INSERT IGNORE INTO sector (sector) VALUES ('Other');",
	r#"
		ALTER TABLE industry
			ADD COLUMN sector VARCHAR(255) NOT NULL DEFAULT 'Other',
			ADD CONSTRAINT industry_sector FOREIGN KEY (sector) REFERENCES sector(sector)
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
	("0004_merge_crypto_sectors_into_defi", M0004_MERGE_CRYPTO_SECTORS_INTO_DEFI),
	("0005_delete_old_crypto_sectors", M0005_DELETE_OLD_CRYPTO_SECTORS),
	("0006_add_sector_to_industry", M0006_ADD_SECTOR_TO_INDUSTRY),
];
