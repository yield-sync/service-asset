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

/**
* Sectors and industries. Runs on every start; INSERT IGNORE keeps existing rows.
*/
pub static SEED: &[&str] = &[
	// Sectors
	r#"
		INSERT IGNORE INTO sector
			(sector)
		VALUES
			('Basic Materials'),
			('Cash'),
			('Communication Services'),
			('Consumer Cyclical'),
			('Consumer Defensive'),
			('Energy'),
			('Financial Services'),
			('Healthcare'),
			('Industrials'),
			('Macro'),
			('Real Estate'),
			('Technology'),
			('Utilities')
		;
	"#,
	// Sectors Custom
	r#"
		INSERT IGNORE INTO sector
			(sector)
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
			('Other'),
			('Synthetic Assets')
		;
	"#,
	// Industries
	r#"
		INSERT IGNORE INTO industry
			(industry)
		VALUES
			('Steel'),
			('Silver'),
			('Other Precious Metals'),
			('Gold'),
			('Copper'),
			('Aluminum'),
			('Paper, Lumber & Forest Products'),
			('Industrial Materials'),
			('Construction Materials'),
			('Chemicals - Specialty'),
			('Chemicals'),
			('Agricultural Inputs'),
			('Telecommunications Services'),
			('Internet Content & Information'),
			('Publishing'),
			('Broadcasting'),
			('Advertising Agencies'),
			('Entertainment'),
			('Travel Lodging'),
			('Travel Services'),
			('Specialty Retail'),
			('Luxury Goods'),
			('Home Improvement'),
			('Residential Construction'),
			('Department Stores'),
			('Personal Products & Services'),
			('Leisure'),
			('Gambling, Resorts & Casinos'),
			('Furnishings, Fixtures & Appliances'),
			('Restaurants'),
			('Auto - Parts'),
			('Auto - Manufacturers'),
			('Auto - Recreational Vehicles'),
			('Auto - Dealerships'),
			('Apparel - Retail'),
			('Apparel - Manufacturers'),
			('Apparel - Footwear & Accessories'),
			('Packaging & Containers'),
			('Tobacco'),
			('Grocery Stores'),
			('Discount Stores'),
			('Household & Personal Products'),
			('Packaged Foods'),
			('Food Distribution'),
			('Food Confectioners'),
			('Agricultural Farm Products'),
			('Education & Training Services'),
			('Beverages - Wineries & Distilleries'),
			('Beverages - Non-Alcoholic'),
			('Beverages - Alcoholic'),
			('Uranium'),
			('Solar'),
			('Oil & Gas Refining & Marketing'),
			('Oil & Gas Midstream'),
			('Oil & Gas Integrated'),
			('Oil & Gas Exploration & Production'),
			('Oil & Gas Equipment & Services'),
			('Oil & Gas Energy'),
			('Oil & Gas Drilling'),
			('Coal'),
			('Shell Companies'),
			('Investment - Banking & Investment Services'),
			('Insurance - Specialty'),
			('Insurance - Reinsurance'),
			('Insurance - Property & Casualty'),
			('Insurance - Life'),
			('Insurance - Diversified'),
			('Insurance - Brokers'),
			('Financial - Mortgages'),
			('Financial - Diversified'),
			('Financial - Data & Stock Exchanges'),
			('Financial - Credit Services'),
			('Financial - Conglomerates'),
			('Financial - Capital Markets'),
			('Banks - Regional'),
			('Banks - Diversified'),
			('Banks'),
			('Asset Management'),
			('Asset Management - Bonds'),
			('Asset Management - Income'),
			('Asset Management - Leveraged'),
			('Asset Management - Cryptocurrency'),
			('Asset Management - Global'),
			('Medical - Specialties'),
			('Medical - Pharmaceuticals'),
			('Medical - Instruments & Supplies'),
			('Medical - Healthcare Plans'),
			('Medical - Healthcare Information Services'),
			('Medical - Equipment & Services'),
			('Medical - Distribution'),
			('Medical - Diagnostics & Research'),
			('Medical - Devices'),
			('Medical - Care Facilities'),
			('Drug Manufacturers - Specialty & Generic'),
			('Drug Manufacturers - General'),
			('Biotechnology'),
			('Waste Management'),
			('Trucking'),
			('Railroads'),
			('Aerospace & Defense'),
			('Marine Shipping'),
			('Integrated Freight & Logistics'),
			('Airlines, Airports & Air Services'),
			('General Transportation'),
			('Manufacturing - Tools & Accessories'),
			('Manufacturing - Textiles'),
			('Manufacturing - Miscellaneous'),
			('Manufacturing - Metal Fabrication'),
			('Industrial - Distribution'),
			('Industrial - Specialties'),
			('Industrial - Pollution & Treatment Controls'),
			('Environmental Services'),
			('Industrial - Machinery'),
			('Industrial - Infrastructure Operations'),
			('Industrial - Capital Goods'),
			('Consulting Services'),
			('Business Equipment & Supplies'),
			('Staffing & Employment Services'),
			('Rental & Leasing Services'),
			('Engineering & Construction'),
			('Security & Protection Services'),
			('Specialty Business Services'),
			('Construction'),
			('Conglomerates'),
			('Electrical Equipment & Parts'),
			('Agricultural - Machinery'),
			('Agricultural - Commodities/Milling'),
			('REIT - Specialty'),
			('REIT - Retail'),
			('REIT - Residential'),
			('REIT - Office'),
			('REIT - Mortgage'),
			('REIT - Industrial'),
			('REIT - Hotel & Motel'),
			('REIT - Healthcare Facilities'),
			('REIT - Diversified'),
			('Real Estate - Services'),
			('Real Estate - Diversified'),
			('Real Estate - Development'),
			('Real Estate - General'),
			('Information Technology Services'),
			('Hardware, Equipment & Parts'),
			('Computer Hardware'),
			('Electronic Gaming & Multimedia'),
			('Software - Services'),
			('Software - Infrastructure'),
			('Software - Application'),
			('Semiconductors'),
			('Media & Entertainment'),
			('Communication Equipment'),
			('Technology Distributors'),
			('Consumer Electronics'),
			('Renewable Utilities'),
			('Regulated Water'),
			('Regulated Gas'),
			('Regulated Electric'),
			('Independent Power Producers'),
			('Diversified Utilities'),
			('General Utilities')
		;
	"#,
	// Industries Custom
	r#"
		INSERT IGNORE INTO industry
			(industry)
		VALUES
			('Decentralized Exchange'),
			('Decentralized Protocol'),
			('Other'),
			('Stablecoin')
		;
	"#,
];
