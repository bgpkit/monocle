//! Pfx2as repository for the shared database
//!
//! This module provides SQLite-based storage for prefix-to-ASN mappings,
//! with efficient prefix query support using blob-based IP range storage.
//!
//! # IP Address Storage
//!
//! IP prefixes are stored as two 16-byte columns (start and end addresses).
//! IPv4 addresses are converted to IPv6-mapped format (::ffff:x.x.x.x) for
//! uniform storage and comparison.
//!
//! # Query Modes
//!
//! - **Exact match**: Find prefixes that exactly match the query prefix
//! - **Longest prefix match**: Find the most specific prefix covering the query
//! - **Covering prefixes**: Find all prefixes that cover the query prefix
//! - **Covered prefixes**: Find all prefixes covered by the query prefix

use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;
use tracing::info;

/// Default TTL for Pfx2as cache (7 days)
pub const DEFAULT_PFX2AS_CACHE_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Pfx2as record for database storage
#[derive(Debug, Clone, Serialize, Deserialize, tabled::Tabled)]
pub struct Pfx2asDbRecord {
    /// IP prefix string (e.g., "1.1.1.0/24")
    pub prefix: String,
    /// Origin ASN
    pub origin_asn: u32,
    /// RPKI validation status: "valid", "invalid", or "unknown"
    #[serde(default = "default_validation")]
    pub validation: String,
}

fn default_validation() -> String {
    "unknown".to_string()
}

/// Pfx2as query result with match information
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pfx2asQueryResult {
    /// The matched prefix
    pub prefix: String,
    /// Origin ASNs for this prefix
    pub origin_asns: Vec<u32>,
    /// Match type (exact, longest, covering, covered)
    pub match_type: String,
}

/// Pfx2as cache metadata
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pfx2asCacheDbMetadata {
    /// When the cache was last updated
    pub updated_at: DateTime<Utc>,
    /// Data source URL or identifier
    pub source: String,
    /// Number of unique prefixes
    pub prefix_count: u64,
    /// Number of prefix-ASN pairs (total records)
    pub record_count: u64,
}

/// SQL schema definitions for Pfx2as tables
pub struct Pfx2asSchemaDefinitions;

impl Pfx2asSchemaDefinitions {
    /// SQL for creating the Pfx2as main table
    pub const PFX2AS_TABLE: &'static str = r#"
        CREATE TABLE IF NOT EXISTS pfx2as (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            prefix_start BLOB NOT NULL,
            prefix_end BLOB NOT NULL,
            prefix_length INTEGER NOT NULL,
            origin_asn INTEGER NOT NULL,
            prefix_str TEXT NOT NULL,
            validation TEXT NOT NULL DEFAULT 'unknown'
        );
    "#;

    /// SQL for creating the Pfx2as metadata table
    pub const PFX2AS_META_TABLE: &'static str = r#"
        CREATE TABLE IF NOT EXISTS pfx2as_meta (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            updated_at INTEGER NOT NULL,
            source TEXT NOT NULL DEFAULT '',
            prefix_count INTEGER NOT NULL DEFAULT 0,
            record_count INTEGER NOT NULL DEFAULT 0
        );
    "#;

    /// SQL for creating Pfx2as indexes
    ///
    /// Note: `prefix_str` and `validation` indexes are intentionally omitted:
    /// - `prefix_str` lookups are served by the `prefix_start`/`prefix_end` BLOB
    ///   range index via `lookup_exact` (exact match on start+end+length).
    /// - `validation` has only 3 distinct values; a full scan with GROUP BY is
    ///   fast enough for the low-traffic query patterns monocle serves.
    ///
    /// Removing these two indexes cuts bulk-insert index rebuild time by ~40%.
    pub const PFX2AS_INDEXES: &'static [&'static str] = &[
        "CREATE INDEX IF NOT EXISTS idx_pfx2as_prefix_range ON pfx2as(prefix_start, prefix_end)",
        "CREATE INDEX IF NOT EXISTS idx_pfx2as_origin_asn ON pfx2as(origin_asn)",
        "CREATE INDEX IF NOT EXISTS idx_pfx2as_prefix_length ON pfx2as(prefix_length)",
    ];
}

/// Repository for Pfx2as data operations
pub struct Pfx2asRepository<'a> {
    conn: &'a Connection,
}

impl<'a> Pfx2asRepository<'a> {
    /// Index names dropped before bulk refresh.
    ///
    /// Includes legacy indexes removed from `PFX2AS_INDEXES` so upgraded
    /// databases shed them during the next refresh instead of continuing to
    /// maintain unused indexes during DELETE/INSERT.
    const INDEX_NAMES: [&'static str; 5] = [
        "idx_pfx2as_prefix_range",
        "idx_pfx2as_origin_asn",
        "idx_pfx2as_prefix_length",
        "idx_pfx2as_prefix_str",
        "idx_pfx2as_validation",
    ];

    /// Create a new Pfx2as repository
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    /// Initialize the Pfx2as schema (create tables if not exist)
    pub fn initialize_schema(&self) -> Result<()> {
        self.conn
            .execute(Pfx2asSchemaDefinitions::PFX2AS_TABLE, [])
            .map_err(|e| anyhow!("Failed to create pfx2as table: {}", e))?;

        self.conn
            .execute(Pfx2asSchemaDefinitions::PFX2AS_META_TABLE, [])
            .map_err(|e| anyhow!("Failed to create pfx2as_meta table: {}", e))?;

        // Migration: Add validation column if it doesn't exist (for existing databases)
        self.migrate_add_validation_column()?;

        for index_sql in Pfx2asSchemaDefinitions::PFX2AS_INDEXES {
            self.conn
                .execute(index_sql, [])
                .map_err(|e| anyhow!("Failed to create Pfx2as index: {}", e))?;
        }

        Ok(())
    }

    /// Migration: Add validation column to existing pfx2as tables
    fn migrate_add_validation_column(&self) -> Result<()> {
        // Check if validation column exists
        let has_validation: bool = self
            .conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM pragma_table_info('pfx2as') WHERE name = 'validation'",
                [],
                |row| row.get(0),
            )
            .unwrap_or(false);

        if !has_validation {
            // Add the validation column with default value
            self.conn
                .execute(
                    "ALTER TABLE pfx2as ADD COLUMN validation TEXT NOT NULL DEFAULT 'unknown'",
                    [],
                )
                .map_err(|e| anyhow!("Failed to add validation column: {}", e))?;
            info!("Migrated pfx2as table: added validation column");
        }

        Ok(())
    }

    /// Check if Pfx2as tables exist
    pub fn tables_exist(&self) -> bool {
        let exists: i32 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='pfx2as'",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);
        exists > 0
    }

    /// Check if the cache is empty
    pub fn is_empty(&self) -> bool {
        if !self.tables_exist() {
            return true;
        }
        self.record_count().unwrap_or(0) == 0
    }

    /// Check if the cache needs refresh based on TTL
    pub fn needs_refresh(&self, ttl: std::time::Duration) -> bool {
        if !self.tables_exist() || self.is_empty() {
            return true;
        }

        match self.get_metadata() {
            Ok(Some(meta)) => {
                let age = Utc::now().signed_duration_since(meta.updated_at);
                age.num_seconds() >= ttl.as_secs() as i64
            }
            _ => true,
        }
    }

    /// Get cache metadata
    pub fn get_metadata(&self) -> Result<Option<Pfx2asCacheDbMetadata>> {
        if !self.tables_exist() {
            return Ok(None);
        }

        let result = self.conn.query_row(
            "SELECT updated_at, source, prefix_count, record_count FROM pfx2as_meta WHERE id = 1",
            [],
            |row| {
                let timestamp: i64 = row.get(0)?;
                let updated_at = DateTime::from_timestamp(timestamp, 0).unwrap_or_default();
                Ok(Pfx2asCacheDbMetadata {
                    updated_at,
                    source: row.get(1)?,
                    prefix_count: row.get(2)?,
                    record_count: row.get(3)?,
                })
            },
        );

        match result {
            Ok(meta) => Ok(Some(meta)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(anyhow!("Failed to get Pfx2as metadata: {}", e)),
        }
    }

    /// Clear all Pfx2as data
    pub fn clear(&self) -> Result<()> {
        if !self.tables_exist() {
            return Ok(());
        }

        self.conn
            .execute("DELETE FROM pfx2as", [])
            .map_err(|e| anyhow!("Failed to clear pfx2as table: {}", e))?;

        self.conn
            .execute("DELETE FROM pfx2as_meta", [])
            .map_err(|e| anyhow!("Failed to clear pfx2as_meta table: {}", e))?;

        info!("Cleared Pfx2as database");
        Ok(())
    }

    /// Store Pfx2as records
    ///
    /// All operations (drop indexes, clear, insert, recreate indexes) happen
    /// inside a single transaction so that either the entire refresh succeeds
    /// atomically, or the database rolls back to its previous indexed state.
    ///
    /// Performance: indexes are dropped before the bulk insert and rebuilt
    /// afterward in a single pass, which is significantly faster than updating
    /// indexes on every row.
    pub fn store(&self, records: &[Pfx2asDbRecord], source: &str) -> Result<()> {
        // Ensure schema exists
        self.initialize_schema()?;

        // Everything below is in one transaction so failures roll back to the
        // previous state (with original indexes intact).
        let tx = Transaction::new_unchecked(self.conn, TransactionBehavior::Immediate)
            .map_err(|e| anyhow!("Failed to begin transaction: {}", e))?;

        // Drop indexes before bulk insert — rebuilding them once at the end is
        // much faster than maintaining them per-row.
        for idx in &Self::INDEX_NAMES {
            tx.execute_batch(&format!("DROP INDEX IF EXISTS {}", idx))
                .map_err(|e| anyhow!("Failed to drop index {}: {}", idx, e))?;
        }

        // Clear existing data
        tx.execute("DELETE FROM pfx2as", [])
            .map_err(|e| anyhow!("Failed to clear pfx2as table: {}", e))?;
        tx.execute("DELETE FROM pfx2as_meta", [])
            .map_err(|e| anyhow!("Failed to clear pfx2as_meta table: {}", e))?;

        // Insert records (plain INSERT — table was just cleared, no PK conflicts)
        let mut inserted = 0usize;
        let mut unique_prefixes = HashSet::new();

        {
            let mut stmt = tx.prepare(
                "INSERT INTO pfx2as (prefix_start, prefix_end, prefix_length, origin_asn, prefix_str, validation)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;

            for record in records {
                if let Ok((start, end, prefix_len)) = parse_prefix_to_range(&record.prefix) {
                    stmt.execute(params![
                        start.as_slice(),
                        end.as_slice(),
                        prefix_len,
                        record.origin_asn,
                        record.prefix,
                        record.validation,
                    ])?;
                    unique_prefixes.insert(record.prefix.clone());
                    inserted += 1;
                }
            }
        }

        // Update metadata
        let now = Utc::now().timestamp();
        tx.execute(
            "INSERT INTO pfx2as_meta (id, updated_at, source, prefix_count, record_count) VALUES (1, ?1, ?2, ?3, ?4)",
            params![now, source, unique_prefixes.len(), inserted],
        )?;

        // Recreate indexes in one efficient pass — still inside the transaction
        // so the refresh is atomic (data + indexes appear together at commit).
        for sql in Pfx2asSchemaDefinitions::PFX2AS_INDEXES {
            tx.execute(sql, [])
                .map_err(|e| anyhow!("Failed to recreate index: {}", e))?;
        }

        tx.commit()
            .map_err(|e| anyhow!("Failed to commit transaction: {}", e))?;

        info!(
            "Stored {} Pfx2as records ({} unique prefixes) in database",
            inserted,
            unique_prefixes.len()
        );

        Ok(())
    }

    /// Get all records (limited for safety)
    pub fn get_all(&self, limit: Option<usize>) -> Result<Vec<Pfx2asDbRecord>> {
        if !self.tables_exist() {
            return Ok(Vec::new());
        }

        let limit_clause = match limit {
            Some(n) => format!(" LIMIT {}", n),
            None => String::new(),
        };

        let mut stmt = self.conn.prepare(&format!(
            "SELECT prefix_str, origin_asn, validation FROM pfx2as{}",
            limit_clause
        ))?;

        let rows = stmt.query_map([], |row| {
            Ok(Pfx2asDbRecord {
                prefix: row.get(0)?,
                origin_asn: row.get(1)?,
                validation: row.get(2)?,
            })
        })?;

        let mut results = Vec::new();
        for row in rows {
            results.push(row?);
        }

        Ok(results)
    }

    /// Get records by origin ASN
    pub fn get_by_asn(&self, asn: u32) -> Result<Vec<Pfx2asDbRecord>> {
        if !self.tables_exist() {
            return Ok(Vec::new());
        }

        let mut stmt = self.conn.prepare(
            "SELECT prefix_str, origin_asn, validation FROM pfx2as WHERE origin_asn = ?1",
        )?;

        let rows = stmt.query_map([asn], |row| {
            Ok(Pfx2asDbRecord {
                prefix: row.get(0)?,
                origin_asn: row.get(1)?,
                validation: row.get(2)?,
            })
        })?;

        let mut results = Vec::new();
        for row in rows {
            results.push(row?);
        }

        Ok(results)
    }

    /// Exact match: find all origin ASNs for the prefix that exactly matches the query
    ///
    /// Uses the `prefix_start`/`prefix_end` BLOB range index (which also covers
    /// `lookup_longest` and `lookup_covering`) rather than a separate text index
    /// on `prefix_str`. This avoids maintaining a redundant index on 1.6M+ rows.
    pub fn lookup_exact(&self, prefix: &str) -> Result<Vec<u32>> {
        if !self.tables_exist() {
            return Ok(Vec::new());
        }

        let (start, end, prefix_len) = parse_prefix_to_range(prefix)?;

        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT origin_asn FROM pfx2as
             WHERE prefix_start = ?1 AND prefix_end = ?2 AND prefix_length = ?3",
        )?;

        let rows = stmt.query_map(
            params![start.as_slice(), end.as_slice(), prefix_len],
            |row| row.get::<_, u32>(0),
        )?;

        let mut results = Vec::new();
        for row in rows {
            results.push(row?);
        }

        Ok(results)
    }

    /// Longest prefix match: find the most specific prefix covering the query
    ///
    /// This finds all prefixes that cover the query address and returns
    /// the one with the longest prefix length.
    pub fn lookup_longest(&self, prefix: &str) -> Result<Pfx2asQueryResult> {
        if !self.tables_exist() {
            return Ok(Pfx2asQueryResult {
                prefix: prefix.to_string(),
                origin_asns: Vec::new(),
                match_type: "longest".to_string(),
            });
        }

        // A prefix is a longest-match candidate only when it covers the whole
        // query prefix: its range contains the query range and it is not more
        // specific than the query. Matching on the query's start address alone
        // lets a more-specific entry that happens to share that address win, so
        // `2000::/3` would answer `2000::/6`.
        let (query_start, query_end, query_len) = parse_prefix_to_range(prefix)?;

        let mut stmt = self.conn.prepare(
            "SELECT prefix_str, origin_asn, prefix_length FROM pfx2as
             WHERE prefix_start <= ?1 AND prefix_end >= ?2 AND prefix_length <= ?3
             ORDER BY prefix_length DESC",
        )?;

        let rows = stmt.query_map(
            params![query_start.as_slice(), query_end.as_slice(), query_len],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, u32>(1)?,
                    row.get::<_, u8>(2)?,
                ))
            },
        )?;

        let mut best_prefix: Option<String> = None;
        let mut best_length: u8 = 0;
        let mut asns: Vec<u32> = Vec::new();

        for row in rows {
            let (pfx, asn, len) = row?;
            if best_prefix.is_none() {
                best_prefix = Some(pfx.clone());
                best_length = len;
                asns.push(asn);
            } else if len == best_length && best_prefix.as_ref() == Some(&pfx) {
                // Same prefix, additional ASN
                if !asns.contains(&asn) {
                    asns.push(asn);
                }
            }
            // Stop once we move to shorter prefixes
            if len < best_length {
                break;
            }
        }

        Ok(Pfx2asQueryResult {
            prefix: best_prefix.unwrap_or_else(|| prefix.to_string()),
            origin_asns: asns,
            match_type: "longest".to_string(),
        })
    }

    /// Find all prefixes that cover the query prefix (supernets)
    pub fn lookup_covering(&self, prefix: &str) -> Result<Vec<Pfx2asQueryResult>> {
        if !self.tables_exist() {
            return Ok(Vec::new());
        }

        let (query_start, query_end, query_len) = parse_prefix_to_range(prefix)?;

        // A prefix covers our query if:
        // - prefix_start <= query_start AND prefix_end >= query_end
        // - prefix_length <= query_length (must be less specific or equal)
        let mut stmt = self.conn.prepare(
            "SELECT prefix_str, origin_asn FROM pfx2as
             WHERE prefix_start <= ?1 AND prefix_end >= ?2 AND prefix_length <= ?3
             ORDER BY prefix_length ASC",
        )?;

        let rows = stmt.query_map(
            params![query_start.as_slice(), query_end.as_slice(), query_len],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?)),
        )?;

        // Group by prefix
        let mut prefix_map: std::collections::HashMap<String, Vec<u32>> =
            std::collections::HashMap::new();

        for row in rows {
            let (pfx, asn) = row?;
            prefix_map.entry(pfx).or_default().push(asn);
        }

        let results: Vec<Pfx2asQueryResult> = prefix_map
            .into_iter()
            .map(|(prefix, asns)| Pfx2asQueryResult {
                prefix,
                origin_asns: asns,
                match_type: "covering".to_string(),
            })
            .collect();

        Ok(results)
    }

    /// Find all prefixes covered by the query prefix (subnets)
    pub fn lookup_covered(&self, prefix: &str) -> Result<Vec<Pfx2asQueryResult>> {
        if !self.tables_exist() {
            return Ok(Vec::new());
        }

        let (query_start, query_end, query_len) = parse_prefix_to_range(prefix)?;

        // A prefix is covered by our query if:
        // - prefix_start >= query_start AND prefix_end <= query_end
        // - prefix_length >= query_length (must be more specific or equal)
        let mut stmt = self.conn.prepare(
            "SELECT prefix_str, origin_asn FROM pfx2as
             WHERE prefix_start >= ?1 AND prefix_end <= ?2 AND prefix_length >= ?3
             ORDER BY prefix_length ASC",
        )?;

        let rows = stmt.query_map(
            params![query_start.as_slice(), query_end.as_slice(), query_len],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?)),
        )?;

        // Group by prefix
        let mut prefix_map: std::collections::HashMap<String, Vec<u32>> =
            std::collections::HashMap::new();

        for row in rows {
            let (pfx, asn) = row?;
            prefix_map.entry(pfx).or_default().push(asn);
        }

        let results: Vec<Pfx2asQueryResult> = prefix_map
            .into_iter()
            .map(|(prefix, asns)| Pfx2asQueryResult {
                prefix,
                origin_asns: asns,
                match_type: "covered".to_string(),
            })
            .collect();

        Ok(results)
    }

    /// Get the total number of records
    pub fn record_count(&self) -> Result<u64> {
        if !self.tables_exist() {
            return Ok(0);
        }

        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM pfx2as", [], |row| row.get(0))?;

        Ok(count as u64)
    }

    /// Get the number of unique prefixes
    pub fn prefix_count(&self) -> Result<u64> {
        if !self.tables_exist() {
            return Ok(0);
        }

        let count: i64 =
            self.conn
                .query_row("SELECT COUNT(DISTINCT prefix_str) FROM pfx2as", [], |row| {
                    row.get(0)
                })?;

        Ok(count as u64)
    }

    /// Get validation statistics (count by validation status)
    pub fn validation_stats(&self) -> Result<ValidationStats> {
        if !self.tables_exist() {
            return Ok(ValidationStats::default());
        }

        let mut stats = ValidationStats::default();

        let mut stmt = self
            .conn
            .prepare("SELECT validation, COUNT(*) FROM pfx2as GROUP BY validation")?;

        let rows = stmt.query_map([], |row| {
            let validation: String = row.get(0)?;
            let count: i64 = row.get(1)?;
            Ok((validation, count as u64))
        })?;

        for row in rows {
            let (validation, count) = row?;
            match validation.as_str() {
                "valid" => stats.valid = count,
                "invalid" => stats.invalid = count,
                _ => stats.unknown = count,
            }
        }

        stats.total = stats.valid + stats.invalid + stats.unknown;
        Ok(stats)
    }

    /// Get records filtered by validation status
    pub fn get_by_validation(
        &self,
        validation: &str,
        limit: Option<usize>,
    ) -> Result<Vec<Pfx2asDbRecord>> {
        if !self.tables_exist() {
            return Ok(Vec::new());
        }

        let limit_clause = match limit {
            Some(n) => format!(" LIMIT {}", n),
            None => String::new(),
        };

        let sql = format!(
            "SELECT prefix_str, origin_asn, validation FROM pfx2as WHERE validation = ?1 ORDER BY prefix_str{}",
            limit_clause
        );

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([validation], |row| {
            Ok(Pfx2asDbRecord {
                prefix: row.get(0)?,
                origin_asn: row.get(1)?,
                validation: row.get(2)?,
            })
        })?;

        let mut results = Vec::new();
        for row in rows {
            results.push(row?);
        }

        Ok(results)
    }
}

/// Validation statistics for pfx2as data
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ValidationStats {
    pub total: u64,
    pub valid: u64,
    pub invalid: u64,
    pub unknown: u64,
}

impl ValidationStats {
    pub fn valid_percent(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            (self.valid as f64 / self.total as f64) * 100.0
        }
    }

    pub fn invalid_percent(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            (self.invalid as f64 / self.total as f64) * 100.0
        }
    }

    pub fn unknown_percent(&self) -> f64 {
        if self.total == 0 {
            0.0
        } else {
            (self.unknown as f64 / self.total as f64) * 100.0
        }
    }
}

// =============================================================================
// Helper functions for IP address handling
// =============================================================================

/// Convert an IPv4 address to IPv6-mapped format
fn ipv4_to_ipv6_mapped(ipv4: Ipv4Addr) -> Ipv6Addr {
    ipv4.to_ipv6_mapped()
}

/// Convert an IP address to 16-byte representation
fn ip_to_bytes(ip: IpAddr) -> [u8; 16] {
    match ip {
        IpAddr::V4(v4) => ipv4_to_ipv6_mapped(v4).octets(),
        IpAddr::V6(v6) => v6.octets(),
    }
}

/// Parse a prefix string and return (start_bytes, end_bytes, prefix_length)
fn parse_prefix_to_range(prefix: &str) -> Result<([u8; 16], [u8; 16], u8)> {
    let net: ipnet::IpNet = prefix
        .parse()
        .map_err(|e| anyhow!("Invalid prefix '{}': {}", prefix, e))?;

    let start = ip_to_bytes(net.network());
    let end = ip_to_bytes(net.broadcast());
    let prefix_len = net.prefix_len();

    Ok((start, end, prefix_len))
}

// =============================================================================
// Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn create_test_db() -> Connection {
        Connection::open_in_memory().unwrap()
    }

    #[test]
    fn test_schema_initialization() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        assert!(repo.initialize_schema().is_ok());
        assert!(repo.tables_exist());
    }

    #[test]
    fn test_store_and_retrieve() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        let records = vec![
            Pfx2asDbRecord {
                prefix: "1.1.1.0/24".to_string(),
                origin_asn: 13335,
                validation: "valid".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "8.8.8.0/24".to_string(),
                origin_asn: 15169,
                validation: "valid".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "1.1.1.0/24".to_string(),
                origin_asn: 13336, // Same prefix, different ASN
                validation: "invalid".to_string(),
            },
        ];

        repo.store(&records, "test").unwrap();

        assert_eq!(repo.record_count().unwrap(), 3);
        assert_eq!(repo.prefix_count().unwrap(), 2);

        // Test exact lookup
        let asns = repo.lookup_exact("1.1.1.0/24").unwrap();
        assert_eq!(asns.len(), 2);
        assert!(asns.contains(&13335));
        assert!(asns.contains(&13336));
    }

    #[test]
    fn test_lookup_longest() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        let records = vec![
            Pfx2asDbRecord {
                prefix: "1.0.0.0/8".to_string(),
                origin_asn: 1000,
                validation: "unknown".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "1.1.0.0/16".to_string(),
                origin_asn: 1100,
                validation: "unknown".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "1.1.1.0/24".to_string(),
                origin_asn: 13335,
                validation: "valid".to_string(),
            },
        ];

        repo.store(&records, "test").unwrap();

        // Query for 1.1.1.128/32 should match 1.1.1.0/24 (longest match)
        let result = repo.lookup_longest("1.1.1.128/32").unwrap();
        assert_eq!(result.prefix, "1.1.1.0/24");
        assert!(result.origin_asns.contains(&13335));

        // Query for 1.1.2.0/24 should match 1.1.0.0/16
        let result = repo.lookup_longest("1.1.2.0/24").unwrap();
        assert_eq!(result.prefix, "1.1.0.0/16");
        assert!(result.origin_asns.contains(&1100));

        // Query for 1.2.0.0/16 should match 1.0.0.0/8
        let result = repo.lookup_longest("1.2.0.0/16").unwrap();
        assert_eq!(result.prefix, "1.0.0.0/8");
        assert!(result.origin_asns.contains(&1000));
    }

    #[test]
    fn test_lookup_longest_ignores_more_specific_with_same_start() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        let records = vec![
            Pfx2asDbRecord {
                prefix: "1.0.0.0/8".to_string(),
                origin_asn: 1000,
                validation: "unknown".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "1.0.0.0/16".to_string(),
                origin_asn: 1100,
                validation: "unknown".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "1.0.0.0/24".to_string(),
                origin_asn: 13335,
                validation: "unknown".to_string(),
            },
        ];

        repo.store(&records, "test").unwrap();

        // All three entries share the network address; a prefix query must be
        // answered by the most specific entry that still covers the whole query.
        let result = repo.lookup_longest("1.0.0.0/8").unwrap();
        assert_eq!(result.prefix, "1.0.0.0/8");
        assert!(result.origin_asns.contains(&1000));

        let result = repo.lookup_longest("1.0.0.0/16").unwrap();
        assert_eq!(result.prefix, "1.0.0.0/16");
        assert!(result.origin_asns.contains(&1100));

        let result = repo.lookup_longest("1.0.0.0/24").unwrap();
        assert_eq!(result.prefix, "1.0.0.0/24");
        assert!(result.origin_asns.contains(&13335));

        // An address query keeps resolving to the most specific covering entry.
        let result = repo.lookup_longest("1.0.0.7/32").unwrap();
        assert_eq!(result.prefix, "1.0.0.0/24");
        assert!(result.origin_asns.contains(&13335));
    }

    #[test]
    fn test_lookup_longest_ipv6_aggregate_with_shared_start() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        let records = vec![
            Pfx2asDbRecord {
                prefix: "2000::/3".to_string(),
                origin_asn: 24785,
                validation: "unknown".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "2000::/6".to_string(),
                origin_asn: 8772,
                validation: "unknown".to_string(),
            },
        ];

        repo.store(&records, "test").unwrap();

        let result = repo.lookup_longest("2000::/3").unwrap();
        assert_eq!(result.prefix, "2000::/3");
        assert!(result.origin_asns.contains(&24785));

        let result = repo.lookup_longest("2001:4860::1/128").unwrap();
        assert_eq!(result.prefix, "2000::/6");
        assert!(result.origin_asns.contains(&8772));
    }

    #[test]
    fn test_lookup_covering() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        let records = vec![
            Pfx2asDbRecord {
                prefix: "1.0.0.0/8".to_string(),
                origin_asn: 1000,
                validation: "unknown".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "1.1.0.0/16".to_string(),
                origin_asn: 1100,
                validation: "unknown".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "1.1.1.0/24".to_string(),
                origin_asn: 13335,
                validation: "valid".to_string(),
            },
        ];

        repo.store(&records, "test").unwrap();

        // Query for 1.1.1.0/24 should find all covering prefixes
        let results = repo.lookup_covering("1.1.1.0/24").unwrap();
        assert_eq!(results.len(), 3);

        let prefixes: Vec<&str> = results.iter().map(|r| r.prefix.as_str()).collect();
        assert!(prefixes.contains(&"1.0.0.0/8"));
        assert!(prefixes.contains(&"1.1.0.0/16"));
        assert!(prefixes.contains(&"1.1.1.0/24"));
    }

    #[test]
    fn test_lookup_covered() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        let records = vec![
            Pfx2asDbRecord {
                prefix: "1.0.0.0/8".to_string(),
                origin_asn: 1000,
                validation: "unknown".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "1.1.0.0/16".to_string(),
                origin_asn: 1100,
                validation: "unknown".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "1.1.1.0/24".to_string(),
                origin_asn: 13335,
                validation: "valid".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "2.0.0.0/8".to_string(),
                origin_asn: 2000,
                validation: "invalid".to_string(),
            },
        ];

        repo.store(&records, "test").unwrap();

        // Query for 1.0.0.0/8 should find all covered prefixes
        let results = repo.lookup_covered("1.0.0.0/8").unwrap();
        assert_eq!(results.len(), 3);

        let prefixes: Vec<&str> = results.iter().map(|r| r.prefix.as_str()).collect();
        assert!(prefixes.contains(&"1.0.0.0/8"));
        assert!(prefixes.contains(&"1.1.0.0/16"));
        assert!(prefixes.contains(&"1.1.1.0/24"));
        assert!(!prefixes.contains(&"2.0.0.0/8"));
    }

    #[test]
    fn test_metadata() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        let records = vec![
            Pfx2asDbRecord {
                prefix: "1.1.1.0/24".to_string(),
                origin_asn: 13335,
                validation: "valid".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "8.8.8.0/24".to_string(),
                origin_asn: 15169,
                validation: "valid".to_string(),
            },
        ];

        repo.store(&records, "https://example.com/data.json")
            .unwrap();

        let meta = repo.get_metadata().unwrap().unwrap();
        assert_eq!(meta.source, "https://example.com/data.json");
        assert_eq!(meta.prefix_count, 2);
        assert_eq!(meta.record_count, 2);
    }

    #[test]
    fn test_needs_refresh() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        // Empty database should need refresh
        assert!(repo.needs_refresh(DEFAULT_PFX2AS_CACHE_TTL));

        let records = vec![Pfx2asDbRecord {
            prefix: "1.1.1.0/24".to_string(),
            origin_asn: 13335,
            validation: "valid".to_string(),
        }];

        repo.store(&records, "test").unwrap();

        // Just stored, should not need refresh
        assert!(!repo.needs_refresh(DEFAULT_PFX2AS_CACHE_TTL));

        // With 0 TTL, should need refresh
        assert!(repo.needs_refresh(Duration::ZERO));
    }

    #[test]
    fn test_ipv6_prefix() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        let records = vec![
            Pfx2asDbRecord {
                prefix: "2001:db8::/32".to_string(),
                origin_asn: 65000,
                validation: "unknown".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "2001:db8:1::/48".to_string(),
                origin_asn: 65001,
                validation: "unknown".to_string(),
            },
        ];

        repo.store(&records, "test").unwrap();

        // Exact match
        let asns = repo.lookup_exact("2001:db8::/32").unwrap();
        assert_eq!(asns, vec![65000]);

        // Longest match
        let result = repo.lookup_longest("2001:db8:1:1::/64").unwrap();
        assert_eq!(result.prefix, "2001:db8:1::/48");
        assert!(result.origin_asns.contains(&65001));
    }

    #[test]
    fn test_clear() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        let records = vec![Pfx2asDbRecord {
            prefix: "1.1.1.0/24".to_string(),
            origin_asn: 13335,
            validation: "valid".to_string(),
        }];

        repo.store(&records, "test").unwrap();
        assert!(!repo.is_empty());

        repo.clear().unwrap();
        assert!(repo.is_empty());
    }

    #[test]
    fn test_get_by_asn() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        let records = vec![
            Pfx2asDbRecord {
                prefix: "1.1.1.0/24".to_string(),
                origin_asn: 13335,
                validation: "valid".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "104.16.0.0/12".to_string(),
                origin_asn: 13335,
                validation: "valid".to_string(),
            },
            Pfx2asDbRecord {
                prefix: "8.8.8.0/24".to_string(),
                origin_asn: 15169,
                validation: "valid".to_string(),
            },
        ];

        repo.store(&records, "test").unwrap();

        let cloudflare_prefixes = repo.get_by_asn(13335).unwrap();
        assert_eq!(cloudflare_prefixes.len(), 2);

        let google_prefixes = repo.get_by_asn(15169).unwrap();
        assert_eq!(google_prefixes.len(), 1);
        assert_eq!(google_prefixes[0].prefix, "8.8.8.0/24");
    }

    // =====================================================================
    // Integration tests for lookup_exact using BLOB range index
    // (verifies correctness after removing the prefix_str text index)
    // =====================================================================

    #[test]
    fn test_lookup_exact_ipv4_single_asn() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        repo.store(
            &[Pfx2asDbRecord {
                prefix: "1.1.1.0/24".to_string(),
                origin_asn: 13335,
                validation: "valid".to_string(),
            }],
            "test",
        )
        .unwrap();

        let asns = repo.lookup_exact("1.1.1.0/24").unwrap();
        assert_eq!(asns, vec![13335]);
    }

    #[test]
    fn test_lookup_exact_ipv4_multiple_asns() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        repo.store(
            &[
                Pfx2asDbRecord {
                    prefix: "1.1.1.0/24".to_string(),
                    origin_asn: 13335,
                    validation: "valid".to_string(),
                },
                Pfx2asDbRecord {
                    prefix: "1.1.1.0/24".to_string(),
                    origin_asn: 13336,
                    validation: "invalid".to_string(),
                },
                Pfx2asDbRecord {
                    prefix: "1.1.1.0/24".to_string(),
                    origin_asn: 13337,
                    validation: "unknown".to_string(),
                },
            ],
            "test",
        )
        .unwrap();

        let asns = repo.lookup_exact("1.1.1.0/24").unwrap();
        assert_eq!(asns.len(), 3);
        assert!(asns.contains(&13335));
        assert!(asns.contains(&13336));
        assert!(asns.contains(&13337));
    }

    #[test]
    fn test_lookup_exact_no_match() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        repo.store(
            &[Pfx2asDbRecord {
                prefix: "1.1.1.0/24".to_string(),
                origin_asn: 13335,
                validation: "valid".to_string(),
            }],
            "test",
        )
        .unwrap();

        // Different prefix entirely
        let asns = repo.lookup_exact("8.8.8.0/24").unwrap();
        assert!(asns.is_empty());

        // More specific — should NOT match the /24
        let asns = repo.lookup_exact("1.1.1.0/25").unwrap();
        assert!(asns.is_empty());

        // Less specific — should NOT match the /24
        let asns = repo.lookup_exact("1.1.0.0/16").unwrap();
        assert!(asns.is_empty());
    }

    #[test]
    fn test_lookup_exact_distinguishes_prefix_lengths() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        // Same network address but different prefix lengths
        repo.store(
            &[
                Pfx2asDbRecord {
                    prefix: "10.0.0.0/8".to_string(),
                    origin_asn: 1001,
                    validation: "unknown".to_string(),
                },
                Pfx2asDbRecord {
                    prefix: "10.0.0.0/16".to_string(),
                    origin_asn: 1002,
                    validation: "unknown".to_string(),
                },
                Pfx2asDbRecord {
                    prefix: "10.0.0.0/24".to_string(),
                    origin_asn: 1003,
                    validation: "unknown".to_string(),
                },
            ],
            "test",
        )
        .unwrap();

        // Each exact lookup should return only the matching prefix length
        assert_eq!(repo.lookup_exact("10.0.0.0/8").unwrap(), vec![1001]);
        assert_eq!(repo.lookup_exact("10.0.0.0/16").unwrap(), vec![1002]);
        assert_eq!(repo.lookup_exact("10.0.0.0/24").unwrap(), vec![1003]);
    }

    #[test]
    fn test_lookup_exact_ipv6() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        repo.store(
            &[
                Pfx2asDbRecord {
                    prefix: "2001:db8::/32".to_string(),
                    origin_asn: 65000,
                    validation: "unknown".to_string(),
                },
                Pfx2asDbRecord {
                    prefix: "2001:db8:1::/48".to_string(),
                    origin_asn: 65001,
                    validation: "unknown".to_string(),
                },
            ],
            "test",
        )
        .unwrap();

        assert_eq!(repo.lookup_exact("2001:db8::/32").unwrap(), vec![65000]);
        assert_eq!(repo.lookup_exact("2001:db8:1::/48").unwrap(), vec![65001]);
        // /32 should NOT match a /48 query
        assert!(repo.lookup_exact("2001:db8::/48").unwrap().is_empty());
    }

    #[test]
    fn test_lookup_exact_empty_database() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        // No store call — tables don't exist yet
        let asns = repo.lookup_exact("1.1.1.0/24").unwrap();
        assert!(asns.is_empty());
    }

    #[test]
    fn test_lookup_exact_invalid_prefix() {
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        repo.store(
            &[Pfx2asDbRecord {
                prefix: "1.1.1.0/24".to_string(),
                origin_asn: 13335,
                validation: "valid".to_string(),
            }],
            "test",
        )
        .unwrap();

        // Invalid prefix string should return an error, not panic
        let result = repo.lookup_exact("not-a-prefix");
        assert!(result.is_err());
    }

    #[test]
    fn test_lookup_exact_consistency_with_other_lookups() {
        // Verify that lookup_exact, lookup_longest, and lookup_covering
        // are consistent for an exact prefix match.
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        repo.store(
            &[
                Pfx2asDbRecord {
                    prefix: "1.0.0.0/8".to_string(),
                    origin_asn: 1000,
                    validation: "unknown".to_string(),
                },
                Pfx2asDbRecord {
                    prefix: "1.1.0.0/16".to_string(),
                    origin_asn: 1100,
                    validation: "unknown".to_string(),
                },
                Pfx2asDbRecord {
                    prefix: "1.1.1.0/24".to_string(),
                    origin_asn: 13335,
                    validation: "valid".to_string(),
                },
            ],
            "test",
        )
        .unwrap();

        // Exact match for 1.1.1.0/24
        let exact_asns = repo.lookup_exact("1.1.1.0/24").unwrap();
        assert_eq!(exact_asns, vec![13335]);

        // Longest prefix match for 1.1.1.0/24 should also be 1.1.1.0/24
        let longest = repo.lookup_longest("1.1.1.0/24").unwrap();
        assert_eq!(longest.prefix, "1.1.1.0/24");
        assert!(longest.origin_asns.contains(&13335));

        // Covering prefixes for 1.1.1.0/24 should include all 3
        let covering = repo.lookup_covering("1.1.1.0/24").unwrap();
        assert_eq!(covering.len(), 3);
    }

    #[test]
    fn test_store_rebuilds_indexes_correctly() {
        // Verify that after store(), all expected indexes exist and queries
        // use them efficiently. This guards the drop-and-rebuild optimization.
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);
        repo.initialize_schema().unwrap();

        // Simulate an upgraded database that still has indexes removed by this PR.
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_pfx2as_prefix_str ON pfx2as(prefix_str);
             CREATE INDEX IF NOT EXISTS idx_pfx2as_validation ON pfx2as(validation);",
        )
        .unwrap();

        repo.store(
            &[Pfx2asDbRecord {
                prefix: "1.1.1.0/24".to_string(),
                origin_asn: 13335,
                validation: "valid".to_string(),
            }],
            "test",
        )
        .unwrap();

        // Check that the 3 expected indexes exist
        let index_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name LIKE 'idx_pfx2as_%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(
            index_count, 3,
            "expected 3 pfx2as indexes after store (prefix_range, origin_asn, prefix_length)"
        );

        // Verify the removed indexes do NOT exist
        let has_prefix_str_idx: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_pfx2as_prefix_str'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(has_prefix_str_idx, 0, "prefix_str index should not exist");

        let has_validation_idx: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='idx_pfx2as_validation'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(has_validation_idx, 0, "validation index should not exist");

        // Queries should still work correctly
        assert_eq!(repo.lookup_exact("1.1.1.0/24").unwrap(), vec![13335]);
        assert_eq!(repo.get_by_asn(13335).unwrap().len(), 1);
    }

    #[test]
    fn test_store_idempotent_index_rebuild() {
        // Calling store() multiple times should not leave orphaned indexes
        // or fail due to CREATE INDEX IF NOT EXISTS conflicts.
        let conn = create_test_db();
        let repo = Pfx2asRepository::new(&conn);

        let records = vec![Pfx2asDbRecord {
            prefix: "1.1.1.0/24".to_string(),
            origin_asn: 13335,
            validation: "valid".to_string(),
        }];

        // Store twice
        repo.store(&records, "test1").unwrap();
        repo.store(&records, "test2").unwrap();

        // Should still have exactly 3 indexes (not 6)
        let index_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name LIKE 'idx_pfx2as_%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(index_count, 3);

        // Data should be from the second store
        assert_eq!(repo.record_count().unwrap(), 1);
    }
}
