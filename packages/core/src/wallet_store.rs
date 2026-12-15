//! Phase 1 `zcash_client_sqlite` storage wrapper (unwired in Phase 1).
//!
//! Implements hardened SQLite open semantics (0700 parent dir, 0600 DB + WAL/SHM files on Unix),
//! non-destructive pre-flight detection of legacy `alpha.1`..`alpha.7` databases before any write,
//! connection PRAGMA configuration, `rarray` virtual table loading, `WalletDb::from_connection`,
//! `WalletMigrator` with the `ext_*` side-table migrations, and `ext_wallet_metadata` binding.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::{get_params_for_network, DynamicNetwork};
use rand::{rand_core::UnwrapErr, rngs::SysRng};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use schemerz::Migration;
use schemerz_rusqlite::RusqliteMigration;
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;
use uuid::Uuid;
use zcash_client_sqlite::util::SystemClock;
use zcash_client_sqlite::wallet::init::migrations::CURRENT_LEAF_MIGRATIONS;
use zcash_client_sqlite::wallet::init::{WalletMigrationError, WalletMigrator};
use zcash_client_sqlite::WalletDb as UpstreamWalletDb;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

/// Type alias for the owned upstream `zcash_client_sqlite::WalletDb` parameterized for this crate.
pub type SqliteWalletDb =
    UpstreamWalletDb<Connection, DynamicNetwork, SystemClock, UnwrapErr<SysRng>>;

/// Type alias for a borrowed-connection `zcash_client_sqlite::WalletDb`.
pub type BorrowedSqliteWalletDb<'a> =
    UpstreamWalletDb<&'a mut Connection, DynamicNetwork, SystemClock, UnwrapErr<SysRng>>;

/// Fixed UUID for the initial `alpha.8` external schema migration (`ext_*` tables).
pub const ALPHA8_EXT_MIGRATION_ID: Uuid =
    Uuid::from_u128(0x9a8f_3c21_7b44_4d1e_a2c0_0000_000a_0801);

/// Fixed UUID for the Phase 2 reservation shim migration (`ext_pending_spends`).
/// Left unmodified in migration history; superseded by `ALPHA8_PHASE3_DROP_SHIM_MIGRATION_ID`.
pub const ALPHA8_PHASE2_SHIM_MIGRATION_ID: Uuid =
    Uuid::from_u128(0x9a8f_3c21_7b44_4d1e_a2c0_0000_000a_0802);

/// Fixed UUID for the Phase 3 migration dropping the temporary `ext_pending_spends` shim.
pub const ALPHA8_PHASE3_DROP_SHIM_MIGRATION_ID: Uuid =
    Uuid::from_u128(0x9a8f_3c21_7b44_4d1e_a2c0_0000_000a_0803);

/// Metadata keys stored in `ext_wallet_metadata`.
pub mod ext_metadata_keys {
    pub const NETWORK: &str = "network";
    pub const UFVK_FINGERPRINT: &str = "ufvk_fingerprint";
    pub const FIRST_SCANNED_HEIGHT: &str = "first_scanned_height";
    pub const FIRST_SCANNED_HASH: &str = "first_scanned_hash";
    pub const BIRTHDAY: &str = "birthday";
    pub const TREE_VALID: &str = "tree_valid";
    pub const SCHEMA_VERSION: &str = "schema_version";
}

const EXT_SCHEMA_VERSION_VALUE: &str = "alpha8_ext_v1";

/// Typed error for opening and validating the `zcash_client_sqlite`-backed wallet store.
#[derive(Error, Debug)]
pub enum WalletDbError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Database error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("Database migration error: {0}")]
    Migration(String),

    #[error(
        "[LEGACY_WALLET_DB] Wallet database at \"{path}\" uses the pre-0.1.0-alpha.8 custom SQLite schema (schema_version={}) and cannot be migrated in place. Your existing database file has not been modified or deleted. Back up or remove \"{path}\" (along with \"{path}-wal\" and \"{path}-shm\" if present) and restart sync to rebuild wallet state from your seed/UFVK and birthday height (on regtest, run: npx zcash-dev regtest wipe --yes).",
        schema_version.as_deref().unwrap_or("unknown")
    )]
    LegacyAlphaDatabase {
        path: String,
        schema_version: Option<String>,
    },

    #[error("Metadata mismatch for '{key}': expected '{expected}', found in database '{found}'")]
    MetadataMismatch {
        key: String,
        expected: String,
        found: String,
    },
}

/// Hardened wrapper around a `zcash_client_sqlite`-initialized SQLite connection.
pub struct WalletStore {
    conn: Connection,
    params: DynamicNetwork,
    path: PathBuf,
}

impl std::fmt::Debug for WalletStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WalletStore")
            .field("path", &self.path)
            .finish()
    }
}

/// External `alpha.8` migration creating the `ext_*` application side tables.
struct Alpha8ExternalSchemaMigration;

impl Migration<Uuid> for Alpha8ExternalSchemaMigration {
    fn id(&self) -> Uuid {
        ALPHA8_EXT_MIGRATION_ID
    }

    fn dependencies(&self) -> HashSet<Uuid> {
        CURRENT_LEAF_MIGRATIONS.iter().copied().collect()
    }

    fn description(&self) -> &'static str {
        "Create alpha.8 application extension tables (ext_wallet_metadata, ext_ironwood_note_meta, ext_wallet_transactions, ext_tx_fetch_queue)."
    }
}

impl RusqliteMigration for Alpha8ExternalSchemaMigration {
    type Error = WalletMigrationError;

    fn up(&self, transaction: &rusqlite::Transaction<'_>) -> Result<(), Self::Error> {
        // Note: `ironwood_received_notes` uses `id INTEGER PRIMARY KEY` in zcash_client_sqlite 0.23.0
        // (not `id_note`), and `ext_wallet_transactions` uses `INTEGER PRIMARY KEY` without
        // `AUTOINCREMENT` because `ExtensionTransaction` forbids writes to `sqlite_sequence`.
        transaction.execute_batch(
            "CREATE TABLE IF NOT EXISTS ext_wallet_metadata (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS ext_ironwood_note_meta (
                note_id INTEGER PRIMARY KEY REFERENCES ironwood_received_notes(id) ON DELETE CASCADE,
                cmx BLOB NOT NULL UNIQUE,
                recipient BLOB NOT NULL
            );

            CREATE TABLE IF NOT EXISTS ext_wallet_transactions (
                id INTEGER PRIMARY KEY,
                txid TEXT NOT NULL,
                action_index INTEGER NOT NULL DEFAULT 0,
                height INTEGER NOT NULL,
                direction TEXT NOT NULL CHECK(direction IN ('in', 'out', 'internal')),
                value INTEGER NOT NULL,
                fee INTEGER,
                memo TEXT,
                counterparty TEXT,
                pool TEXT NOT NULL CHECK(pool = 'ironwood'),
                created_at INTEGER NOT NULL,
                UNIQUE(txid, action_index, direction)
            );
            CREATE INDEX IF NOT EXISTS ext_idx_wallet_transactions_txid
                ON ext_wallet_transactions(txid);
            CREATE INDEX IF NOT EXISTS ext_idx_wallet_transactions_height
                ON ext_wallet_transactions(height);
            CREATE INDEX IF NOT EXISTS ext_idx_wallet_transactions_direction
                ON ext_wallet_transactions(direction);

            CREATE TABLE IF NOT EXISTS ext_tx_fetch_queue (
                txid TEXT PRIMARY KEY,
                height INTEGER NOT NULL,
                status TEXT NOT NULL CHECK(status IN ('pending', 'failed', 'done')),
                attempts INTEGER NOT NULL DEFAULT 0,
                last_error TEXT,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS ext_idx_tx_fetch_queue_status
                ON ext_tx_fetch_queue(status);",
        )?;
        Ok(())
    }
}

/// Phase 2 temporary reservation shim migration creating `ext_pending_spends`.
/// Replaced by `OutputLockStore` + `ironwood_received_note_spends` in Phase 3.
struct Phase2ReservationShimMigration;

impl Migration<Uuid> for Phase2ReservationShimMigration {
    fn id(&self) -> Uuid {
        ALPHA8_PHASE2_SHIM_MIGRATION_ID
    }

    fn dependencies(&self) -> HashSet<Uuid> {
        [ALPHA8_EXT_MIGRATION_ID].into_iter().collect()
    }

    fn description(&self) -> &'static str {
        "Create Phase 2 ext_pending_spends reservation shim table."
    }
}

impl RusqliteMigration for Phase2ReservationShimMigration {
    type Error = WalletMigrationError;

    fn up(&self, transaction: &rusqlite::Transaction<'_>) -> Result<(), Self::Error> {
        transaction.execute_batch(
            "CREATE TABLE IF NOT EXISTS ext_pending_spends (
                nullifier BLOB PRIMARY KEY,
                note_id INTEGER REFERENCES ironwood_received_notes(id) ON DELETE SET NULL,
                txid BLOB NOT NULL,
                created_at INTEGER NOT NULL,
                expiry_height INTEGER NOT NULL,
                state TEXT NOT NULL CHECK(state IN ('reserved', 'broadcast', 'mined')),
                owner_pid INTEGER NOT NULL,
                heartbeat_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS ext_idx_pending_spends_txid
                ON ext_pending_spends(txid);
            CREATE INDEX IF NOT EXISTS ext_idx_pending_spends_state
                ON ext_pending_spends(state);",
        )?;
        Ok(())
    }
}

/// Phase 3 migration dropping the temporary `ext_pending_spends` table after switching
/// to upstream `OutputLockStore` + `WalletWrite::store_transactions_to_be_sent`.
struct Phase3DropPendingSpendsMigration;

impl Migration<Uuid> for Phase3DropPendingSpendsMigration {
    fn id(&self) -> Uuid {
        ALPHA8_PHASE3_DROP_SHIM_MIGRATION_ID
    }

    fn dependencies(&self) -> HashSet<Uuid> {
        [ALPHA8_PHASE2_SHIM_MIGRATION_ID].into_iter().collect()
    }

    fn description(&self) -> &'static str {
        "Drop temporary Phase 2 ext_pending_spends reservation shim table."
    }
}

impl RusqliteMigration for Phase3DropPendingSpendsMigration {
    type Error = WalletMigrationError;

    fn up(&self, transaction: &rusqlite::Transaction<'_>) -> Result<(), Self::Error> {
        transaction.execute_batch(
            "DROP INDEX IF EXISTS ext_idx_pending_spends_txid;
             DROP INDEX IF EXISTS ext_idx_pending_spends_state;
             DROP TABLE IF EXISTS ext_pending_spends;",
        )?;
        Ok(())
    }
}

/// Returns the list of external `schemerz` migrations required by `alpha.8`.
pub fn alpha8_external_migrations() -> Vec<Box<dyn RusqliteMigration<Error = WalletMigrationError>>>
{
    vec![
        Box::new(Alpha8ExternalSchemaMigration),
        Box::new(Phase2ReservationShimMigration),
        Box::new(Phase3DropPendingSpendsMigration),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DbLayoutKind {
    Fresh,
    ExistingAlpha8,
}

fn companion_path(db_path: &Path, suffix: &str) -> PathBuf {
    let mut os: OsString = db_path.as_os_str().to_os_string();
    os.push(suffix);
    PathBuf::from(os)
}

#[cfg(unix)]
fn enforce_dir_permissions(parent: &Path) -> Result<(), std::io::Error> {
    let mut perms = fs::metadata(parent)?.permissions();
    perms.set_mode(0o700);
    fs::set_permissions(parent, perms)
}

#[cfg(not(unix))]
fn enforce_dir_permissions(_parent: &Path) -> Result<(), std::io::Error> {
    // Windows relies on user profile directory ACLs; POSIX chmod 0700 is skipped.
    Ok(())
}

#[cfg(unix)]
fn chmod_0600_if_exists(path: &Path) -> Result<(), std::io::Error> {
    if path.exists() {
        let mut perms = fs::metadata(path)?.permissions();
        perms.set_mode(0o600);
        fs::set_permissions(path, perms)?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn chmod_0600_if_exists(_path: &Path) -> Result<(), std::io::Error> {
    // Windows relies on user profile file ACLs; POSIX chmod 0600 is skipped.
    Ok(())
}

fn enforce_db_and_sidecar_permissions(db_path: &Path) -> Result<(), std::io::Error> {
    chmod_0600_if_exists(db_path)?;
    chmod_0600_if_exists(&companion_path(db_path, "-wal"))?;
    chmod_0600_if_exists(&companion_path(db_path, "-shm"))?;
    Ok(())
}

/// Inspects an existing SQLite database file read-only before any PRAGMA or write,
/// returning `Err(WalletDbError::LegacyAlphaDatabase)` if an `alpha.1`..`alpha.7` schema is found.
fn detect_existing_db_layout(db_path: &Path) -> Result<DbLayoutKind, WalletDbError> {
    if !db_path.exists() {
        return Ok(DbLayoutKind::Fresh);
    }

    // Zero-byte files (e.g. from `NamedTempFile`) are treated as fresh uninitialized databases.
    if fs::metadata(db_path)?.len() == 0 {
        return Ok(DbLayoutKind::Fresh);
    }

    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(db_path, flags)?;

    let mut stmt = conn.prepare(
        "SELECT name FROM sqlite_master WHERE type = 'table'
         AND name IN ('schemer_migrations', 'accounts', 'wallet_metadata', 'received_notes', 'schema_migrations')",
    )?;
    let tables: HashSet<String> = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<HashSet<_>, _>>()?;

    let has_schemer = tables.contains("schemer_migrations");
    let has_accounts = tables.contains("accounts");
    let has_legacy_table = tables.contains("wallet_metadata")
        || tables.contains("received_notes")
        || tables.contains("schema_migrations");

    if !has_schemer && has_legacy_table {
        let schema_version = if tables.contains("wallet_metadata") {
            conn.query_row(
                "SELECT value FROM wallet_metadata WHERE key = 'schema_version'",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
        } else {
            None
        };

        return Err(WalletDbError::LegacyAlphaDatabase {
            path: db_path.display().to_string(),
            schema_version,
        });
    }

    if has_schemer && has_accounts {
        Ok(DbLayoutKind::ExistingAlpha8)
    } else if tables.is_empty() {
        Ok(DbLayoutKind::Fresh)
    } else {
        Ok(DbLayoutKind::ExistingAlpha8)
    }
}

impl WalletStore {
    /// Opens or initializes a hardened `zcash_client_sqlite` wallet database at `db_path`.
    ///
    /// Performs non-destructive legacy `alpha.x` schema detection before any SQLite write.
    pub fn open_or_create(
        db_path: &Path,
        network: &str,
        ufvk_fingerprint: &str,
        birthday: Option<u32>,
    ) -> Result<Self, WalletDbError> {
        // 1. Enforce parent directory creation and 0700 permissions (Unix).
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
                enforce_dir_permissions(parent)?;
            }
        }

        // 2. Pre-flight legacy alpha.x detection BEFORE any read-write open, PRAGMA, or write.
        let layout = detect_existing_db_layout(db_path)?;

        // 3. Enforce 0600 on any existing DB/WAL/SHM files before opening read-write.
        enforce_db_and_sidecar_permissions(db_path)?;

        // 4. Open read-write connection and immediately harden PRAGMAs + permissions.
        let mut conn = Connection::open(db_path)?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;",
        )?;
        enforce_db_and_sidecar_permissions(db_path)?;

        // 5. Load required rusqlite rarray virtual table module before constructing WalletDb.
        rusqlite::vtab::array::load_module(&conn)?;

        // 6. Wrap connection in zcash_client_sqlite::WalletDb and run migrations + ext_* schema.
        let params = get_params_for_network(network);
        {
            let mut wdb = UpstreamWalletDb::from_connection(
                &mut conn,
                params.clone(),
                SystemClock,
                UnwrapErr(SysRng),
            );
            WalletMigrator::new()
                .with_external_migrations(alpha8_external_migrations())
                .init_or_migrate(&mut wdb)
                .map_err(|e| WalletDbError::Migration(e.to_string()))?;

            // 7. Bind (fresh) or validate (re-open) ext_wallet_metadata via ExtensionTransaction.
            Self::bind_or_verify_metadata(&mut wdb, layout, network, ufvk_fingerprint, birthday)?;
        }

        // 8. Re-enforce 0600 after WAL/migration creation of -wal and -shm files.
        enforce_db_and_sidecar_permissions(db_path)?;

        Ok(Self {
            conn,
            params,
            path: db_path.to_path_buf(),
        })
    }

    fn bind_or_verify_metadata(
        wdb: &mut BorrowedSqliteWalletDb<'_>,
        layout: DbLayoutKind,
        network: &str,
        ufvk_fingerprint: &str,
        birthday: Option<u32>,
    ) -> Result<(), WalletDbError> {
        wdb.transactionally_with_extension(|_, ext| {
            let get_meta = |key: &str| -> Result<Option<String>, WalletDbError> {
                Ok(ext
                    .query_row(
                        "SELECT value FROM ext_wallet_metadata WHERE key = ?1",
                        params![key],
                        |row| row.get(0),
                    )
                    .optional()?)
            };
            let set_meta = |key: &str, val: &str| -> Result<(), WalletDbError> {
                ext.execute(
                    "INSERT OR REPLACE INTO ext_wallet_metadata (key, value) VALUES (?1, ?2)",
                    params![key, val],
                )?;
                Ok(())
            };

            match layout {
                DbLayoutKind::ExistingAlpha8 => {
                    let stored_network = get_meta(ext_metadata_keys::NETWORK)?;
                    match stored_network {
                        Some(ref existing) if existing == network => {}
                        Some(existing) => {
                            return Err(WalletDbError::MetadataMismatch {
                                key: ext_metadata_keys::NETWORK.to_string(),
                                expected: network.to_string(),
                                found: existing,
                            });
                        }
                        None => {
                            return Err(WalletDbError::MetadataMismatch {
                                key: ext_metadata_keys::NETWORK.to_string(),
                                expected: network.to_string(),
                                found: "<missing>".to_string(),
                            });
                        }
                    }

                    let stored_fp = get_meta(ext_metadata_keys::UFVK_FINGERPRINT)?;
                    match stored_fp {
                        Some(ref existing) if existing == ufvk_fingerprint => {}
                        Some(existing) => {
                            return Err(WalletDbError::MetadataMismatch {
                                key: ext_metadata_keys::UFVK_FINGERPRINT.to_string(),
                                expected: ufvk_fingerprint.to_string(),
                                found: existing,
                            });
                        }
                        None => {
                            return Err(WalletDbError::MetadataMismatch {
                                key: ext_metadata_keys::UFVK_FINGERPRINT.to_string(),
                                expected: ufvk_fingerprint.to_string(),
                                found: "<missing>".to_string(),
                            });
                        }
                    }
                }
                DbLayoutKind::Fresh => {
                    set_meta(ext_metadata_keys::NETWORK, network)?;
                    set_meta(ext_metadata_keys::UFVK_FINGERPRINT, ufvk_fingerprint)?;
                    if let Some(bday) = birthday {
                        set_meta(ext_metadata_keys::BIRTHDAY, &bday.to_string())?;
                    }
                    set_meta(ext_metadata_keys::TREE_VALID, "true")?;
                    set_meta(ext_metadata_keys::SCHEMA_VERSION, EXT_SCHEMA_VERSION_VALUE)?;
                }
            }

            Ok(())
        })
    }

    /// Reads an `ext_wallet_metadata` entry by key.
    pub fn get_metadata(&mut self, key: &str) -> Result<Option<String>, WalletDbError> {
        let mut wdb = self.wallet_db_mut();
        wdb.transactionally_with_extension(|_, ext| {
            Ok(ext
                .query_row(
                    "SELECT value FROM ext_wallet_metadata WHERE key = ?1",
                    params![key],
                    |row| row.get(0),
                )
                .optional()?)
        })
    }

    /// Returns a shared reference to the underlying `rusqlite::Connection`.
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// Returns a mutable reference to the underlying `rusqlite::Connection`.
    pub fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }

    /// Returns the filesystem path associated with this wallet store.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns the network parameters bound to this wallet store.
    pub fn params(&self) -> &DynamicNetwork {
        &self.params
    }

    /// Constructs a borrowed `zcash_client_sqlite::WalletDb` view over this connection.
    pub fn wallet_db_mut(&mut self) -> BorrowedSqliteWalletDb<'_> {
        UpstreamWalletDb::from_connection(
            &mut self.conn,
            self.params.clone(),
            SystemClock,
            UnwrapErr(SysRng),
        )
    }

    /// Consumes this wrapper and returns an owned `zcash_client_sqlite::WalletDb`.
    pub fn into_wallet_db(self) -> SqliteWalletDb {
        UpstreamWalletDb::from_connection(self.conn, self.params, SystemClock, UnwrapErr(SysRng))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    /// Builds a minimal pre-alpha.8 custom-schema database (legacy `wallet_metadata` with
    /// `schema_version = 3`) without using any removed legacy module.
    fn create_legacy_alpha7_db(db_path: &Path) {
        let conn = Connection::open(db_path).expect("open legacy db");
        conn.execute_batch(
            "CREATE TABLE schema_migrations (version INTEGER PRIMARY KEY, applied_at TEXT);
             CREATE TABLE wallet_metadata (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO wallet_metadata (key, value) VALUES ('schema_version', '3');
             CREATE TABLE scanned_blocks (height INTEGER PRIMARY KEY, hash BLOB, time INTEGER);
             CREATE TABLE received_notes (id INTEGER PRIMARY KEY, value_zatoshis INTEGER);",
        )
        .expect("create legacy schema");
    }

    #[test]
    fn test_wallet_store_fresh_open_and_idempotent_reopen() {
        let dir = tempdir().expect("tempdir");
        let db_path = dir.path().join("nested").join("wallet.db");

        {
            let mut store =
                WalletStore::open_or_create(&db_path, "regtest", "fp_abc123", Some(100))
                    .expect("fresh open succeeds");

            assert_eq!(
                store
                    .get_metadata(ext_metadata_keys::NETWORK)
                    .expect("get network")
                    .as_deref(),
                Some("regtest")
            );
            assert_eq!(
                store
                    .get_metadata(ext_metadata_keys::UFVK_FINGERPRINT)
                    .expect("get fp")
                    .as_deref(),
                Some("fp_abc123")
            );

            let table_exists = |name: &str| -> bool {
                store
                    .conn()
                    .query_row(
                        "SELECT name FROM sqlite_master WHERE type = 'table' AND name = ?1",
                        params![name],
                        |row| row.get::<_, String>(0),
                    )
                    .optional()
                    .expect("query sqlite_master")
                    .is_some()
            };

            assert!(table_exists("accounts"));
            assert!(table_exists("ironwood_received_notes"));
            assert!(table_exists("schemer_migrations"));
            assert!(table_exists("ext_wallet_metadata"));
            assert!(table_exists("ext_ironwood_note_meta"));
            assert!(table_exists("ext_wallet_transactions"));
            assert!(table_exists("ext_tx_fetch_queue"));
            assert!(!table_exists("ext_pending_spends"));
        }

        // Re-open must be idempotent
        let mut reopened = WalletStore::open_or_create(&db_path, "regtest", "fp_abc123", Some(200))
            .expect("idempotent reopen succeeds");
        assert_eq!(
            reopened
                .get_metadata(ext_metadata_keys::BIRTHDAY)
                .expect("get birthday")
                .as_deref(),
            Some("100")
        );
    }

    #[cfg(unix)]
    #[test]
    fn test_wallet_store_unix_permissions() {
        let dir = tempdir().expect("tempdir");
        let parent_dir = dir.path().join("restricted_dir");
        let db_path = parent_dir.join("wallet.db");

        let _store = WalletStore::open_or_create(&db_path, "regtest", "fp_perm", None)
            .expect("open succeeds");

        let dir_mode = fs::metadata(&parent_dir)
            .expect("dir metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(dir_mode, 0o700, "parent directory must have 0700 mode");

        let db_mode = fs::metadata(&db_path)
            .expect("db metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(db_mode, 0o600, "db file must have 0600 mode");

        for suffix in ["-wal", "-shm"] {
            let sidecar = companion_path(&db_path, suffix);
            if sidecar.exists() {
                let mode = fs::metadata(&sidecar)
                    .expect("sidecar metadata")
                    .permissions()
                    .mode()
                    & 0o777;
                assert_eq!(mode, 0o600, "sidecar {suffix} must have 0600 mode");
            }
        }
    }

    #[test]
    fn test_wallet_store_pragmas_readback() {
        let dir = tempdir().expect("tempdir");
        let db_path = dir.path().join("pragmas.db");

        let store = WalletStore::open_or_create(&db_path, "testnet", "fp_pragma", None)
            .expect("open succeeds");

        let journal_mode: String = store
            .conn()
            .query_row("PRAGMA journal_mode", [], |r| r.get(0))
            .expect("read journal_mode");
        let synchronous: i64 = store
            .conn()
            .query_row("PRAGMA synchronous", [], |r| r.get(0))
            .expect("read synchronous");
        let busy_timeout: i64 = store
            .conn()
            .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
            .expect("read busy_timeout");
        let foreign_keys: i64 = store
            .conn()
            .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
            .expect("read foreign_keys");

        assert_eq!(journal_mode.to_lowercase(), "wal");
        assert_eq!(synchronous, 2, "synchronous=FULL should read back as 2");
        assert_eq!(busy_timeout, 5000);
        assert_eq!(foreign_keys, 1, "foreign_keys=ON should read back as 1");
    }

    #[test]
    fn test_wallet_store_rejects_legacy_alpha_db_without_modifying_file() {
        let dir = tempdir().expect("tempdir");
        let db_path = dir.path().join("legacy_alpha.db");

        create_legacy_alpha7_db(&db_path);

        let before_bytes = fs::read(&db_path).expect("read legacy db before");
        assert!(!before_bytes.is_empty());

        let err = WalletStore::open_or_create(&db_path, "regtest", "fp_legacy", Some(1))
            .expect_err("legacy db must be rejected");

        match &err {
            WalletDbError::LegacyAlphaDatabase {
                path,
                schema_version,
            } => {
                assert_eq!(path, &db_path.display().to_string());
                assert_eq!(schema_version.as_deref(), Some("3"));
            }
            other => panic!("expected LegacyAlphaDatabase error, got: {other:?}"),
        }

        let msg = err.to_string();
        assert!(
            msg.starts_with("[LEGACY_WALLET_DB]"),
            "error message must start with [LEGACY_WALLET_DB], got: {msg}"
        );
        assert!(msg.contains("schema_version=3"));
        assert!(msg.contains("npx zcash-dev regtest wipe --yes"));

        let after_bytes = fs::read(&db_path).expect("read legacy db after");
        assert_eq!(
            before_bytes, after_bytes,
            "legacy database file bytes must be completely unchanged"
        );
    }

    #[test]
    fn test_wallet_store_metadata_mismatch_on_reopen() {
        let dir = tempdir().expect("tempdir");
        let db_path = dir.path().join("mismatch.db");

        {
            let _store = WalletStore::open_or_create(&db_path, "regtest", "fp_original", None)
                .expect("initial open");
        }

        let net_err = WalletStore::open_or_create(&db_path, "testnet", "fp_original", None)
            .expect_err("network mismatch must fail");
        assert!(
            matches!(
                net_err,
                WalletDbError::MetadataMismatch { ref key, .. } if key == ext_metadata_keys::NETWORK
            ),
            "unexpected network mismatch error: {net_err:?}"
        );

        let fp_err = WalletStore::open_or_create(&db_path, "regtest", "fp_different", None)
            .expect_err("ufvk fingerprint mismatch must fail");
        assert!(
            matches!(
                fp_err,
                WalletDbError::MetadataMismatch { ref key, .. } if key == ext_metadata_keys::UFVK_FINGERPRINT
            ),
            "unexpected fingerprint mismatch error: {fp_err:?}"
        );
    }
}
