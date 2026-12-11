//! Opening the library database and keeping its schema current.
//!
//! A library records two versions:
//!
//! - the **schema version**, `library_info.schema_version`: how many
//!   migrations it has had, so which ones a newer app still has to run;
//! - the **compatibility floor**, `PRAGMA user_version`: the oldest schema an
//!   app must understand to open the library at all.
//!
//! Most migrations only add things an older app can ignore and can't damage
//! (see [`Migration::raises_floor`]), and leave the floor where it was. An
//! older app opens a library whose floor it meets, newer schema or not, and
//! works on it as usual, read-write: it runs no migrations and leaves both
//! versions alone. It refuses a library whose floor is above what it knows.

use std::path::Path;
use std::time::Duration;

use rusqlite::types::Type;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::error::{Error, Result};

/// One step of the schema.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Migration {
    pub sql: &'static str,
    /// Whether an older app, one that doesn't know this migration, can no
    /// longer be trusted with the library once it has run, so the
    /// compatibility floor moves up to it.
    ///
    /// Older apps open a library whose floor they meet read-write, so a
    /// migration is additive (false) only if every write an older app can
    /// make leaves what it added correct: new tables whose rows an older
    /// app's deletes and merges remove only when they should go anyway
    /// (`ON DELETE CASCADE`), and that never stop it deleting or pruning
    /// anything; new nullable columns whose meaning holds whatever an older
    /// app does to the rest of the row, such as a cache checked against
    /// something an older app updates anyway. Renamed or dropped columns, new
    /// constraints on old tables, changed meanings, and data that has to be
    /// kept in step with old columns raise the floor. When in doubt, raise
    /// it: that costs older apps access, guessing wrong costs data.
    pub raises_floor: bool,
}

/// Migrations in order. Migration `n` (1-based) moves the schema from
/// version `n - 1` to `n`. Never edit a migration once released: add a new one.
///
/// Every migration up to 5 raises the floor whatever it does, because the
/// floor began at 5: Magnitide 0.11.0 and earlier read `user_version` as the
/// schema version and run every migration above it, so a library they can
/// open must have a floor of at least 5 (an older one would have them rerun
/// migrations already applied), and those before 5 must stay refused.
/// docs/architecture.md (Schema versions) has what each would be on its own merits.
pub(crate) const MIGRATIONS: &[Migration] = &[
    Migration { sql: include_str!("migrations/0001_initial.sql"), raises_floor: true },
    Migration { sql: include_str!("migrations/0002_file_metadata_written.sql"), raises_floor: true },
    Migration { sql: include_str!("migrations/0003_omnibus_series.sql"), raises_floor: true },
    Migration { sql: include_str!("migrations/0004_shelves.sql"), raises_floor: true },
    Migration { sql: include_str!("migrations/0005_reading_positions.sql"), raises_floor: true },
];

// Checked when building: releases up to 0.11.0 read `user_version` as the
// schema version and migrate from it, so it must never be below what they'd
// expect, not even partway through an upgrade.
const _: () = {
    let mut i = 0;
    while i < 5 {
        assert!(MIGRATIONS[i].raises_floor, "migrations 1-5 must raise the floor (see MIGRATIONS)");
        i += 1;
    }
};

/// The schema version this build creates and understands.
pub const SCHEMA_VERSION: u32 = MIGRATIONS.len() as u32;

/// The compatibility floor of a library at [`SCHEMA_VERSION`]: Magnitide
/// releases that understand at least this schema can open what this one writes.
pub const SCHEMA_FLOOR: u32 = floor_at(MIGRATIONS, SCHEMA_VERSION);

/// `library_info` key holding the schema version.
const SCHEMA_VERSION_KEY: &str = "schema_version";

/// The floor of a library that has had the first `version` of `migrations`:
/// the last of them that raises it.
const fn floor_at(migrations: &[Migration], version: u32) -> u32 {
    let mut v = version as usize;
    while v > 0 {
        if migrations[v - 1].raises_floor {
            return v as u32;
        }
        v -= 1;
    }
    0
}

/// A library's schema version and compatibility floor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchemaVersions {
    pub version: u32,
    pub floor: u32,
}

pub(crate) fn open(path: &Path, create: bool) -> Result<Connection> {
    let mut flags = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    if create {
        flags |= OpenFlags::SQLITE_OPEN_CREATE;
    }
    let conn = Connection::open_with_flags(path, flags)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    // WAL lets readers proceed while a write is in progress; NORMAL sync is
    // durable across app crashes (not power loss mid-commit), the usual
    // trade-off for WAL.
    let mode: String = conn.pragma_update_and_check(None, "journal_mode", "WAL", |r| r.get(0))?;
    debug_assert!(mode.eq_ignore_ascii_case("wal") || mode.eq_ignore_ascii_case("memory"), "journal_mode {mode}");
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", true)?;
    Ok(conn)
}

pub(crate) fn schema_versions(conn: &Connection) -> Result<SchemaVersions> {
    let (versions, _) = read_versions(conn)?;
    Ok(versions)
}

/// The library's versions, and the schema version as `library_info` records
/// it. Libraries from before the floor (0.11.0 and earlier) don't record it:
/// their `user_version` is the schema version, and the floor too.
fn read_versions(conn: &Connection) -> Result<(SchemaVersions, Option<u32>)> {
    let floor: u32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let has_info = conn
        .query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'library_info'", [], |_| Ok(()))
        .optional()?
        .is_some();
    let recorded = if has_info {
        conn.query_row("SELECT value FROM library_info WHERE key = ?", [SCHEMA_VERSION_KEY], |r| r.get::<_, String>(0))
            .optional()?
            .map(|v| {
                v.parse::<u32>().map_err(|e| rusqlite::Error::FromSqlConversionFailure(0, Type::Text, Box::new(e)))
            })
            .transpose()?
    } else {
        None
    };
    // Never below the floor: a library is at least as new as its floor says.
    let version = recorded.unwrap_or(0).max(floor);
    Ok((SchemaVersions { version, floor }, recorded))
}

/// Bring the schema up to [`SCHEMA_VERSION`], or check that this build can
/// work on a newer one. Returns the versions before migrating.
pub(crate) fn migrate(conn: &mut Connection) -> Result<SchemaVersions> {
    migrate_with(conn, MIGRATIONS)
}

/// [`migrate`] with the given migrations standing in for this build's, so
/// tests can play an older or newer Magnitide. Each migration runs in its own
/// transaction together with the version updates, so a failure leaves the
/// library at the last complete version.
fn migrate_with(conn: &mut Connection, migrations: &[Migration]) -> Result<SchemaVersions> {
    let known = migrations.len() as u32;
    let (start, recorded) = read_versions(conn)?;
    if start.floor > known {
        return Err(Error::SchemaTooNew { found: start.version, floor: start.floor, supported: known });
    }
    if start.version >= known {
        // Current, or newer but within reach: nothing to run, and a newer
        // library's versions are left as they are. A current one from before
        // the floor gets its schema version recorded.
        if start.version == known && known > 0 && recorded != Some(known) {
            record_version(conn, known)?;
        }
        return Ok(start);
    }
    for (i, m) in migrations.iter().enumerate().skip(start.version as usize) {
        let version = i as u32 + 1;
        let tx = conn.transaction()?;
        tx.execute_batch(m.sql)?;
        record_version(&tx, version)?;
        tx.pragma_update(None, "user_version", floor_at(migrations, version).max(start.floor))?;
        tx.commit()?;
    }
    Ok(start)
}

fn record_version(conn: &Connection, version: u32) -> Result<()> {
    conn.execute(
        "INSERT INTO library_info (key, value) VALUES (?, ?) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        params![SCHEMA_VERSION_KEY, version.to_string()],
    )?;
    Ok(())
}

/// Make `conn` what Magnitide 0.11.0 or earlier left at schema `version`:
/// the first `version` migrations, `user_version` set to it, and nothing in
/// `library_info` about it.
#[cfg(test)]
pub(crate) fn make_pre_floor_library(conn: &Connection, version: u32) {
    for m in &MIGRATIONS[..version as usize] {
        conn.execute_batch(m.sql).unwrap();
    }
    conn.pragma_update(None, "user_version", version).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn versions(conn: &Connection) -> (u32, u32) {
        let v = schema_versions(conn).unwrap();
        (v.version, v.floor)
    }

    fn recorded(conn: &Connection) -> Option<u32> {
        read_versions(conn).unwrap().1
    }

    fn table_exists(conn: &Connection, name: &str) -> bool {
        conn.query_row("SELECT 1 FROM sqlite_master WHERE name = ?", [name], |_| Ok(())).optional().unwrap().is_some()
    }

    /// This build's migrations and then `extra`: a newer Magnitide.
    fn newer(extra: &[Migration]) -> Vec<Migration> {
        MIGRATIONS.iter().chain(extra).copied().collect()
    }

    const ADDITIVE: Migration = Migration {
        sql: "CREATE TABLE future_notes (
                  book_id INTEGER NOT NULL REFERENCES books (id) ON DELETE CASCADE,
                  note    TEXT NOT NULL
              ) STRICT;
              ALTER TABLE books ADD COLUMN future_flag TEXT;",
        raises_floor: false,
    };

    const BREAKING: Migration = Migration { sql: "ALTER TABLE books RENAME COLUMN title TO name;", raises_floor: true };

    fn schema(conn: &Connection) -> Vec<(String, String, Option<String>)> {
        let mut stmt = conn.prepare("SELECT type, name, sql FROM sqlite_master ORDER BY type, name").unwrap();
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().collect::<rusqlite::Result<_>>().unwrap()
    }

    #[test]
    fn migrates_fresh_database_once() {
        let mut conn = Connection::open_in_memory().unwrap();
        assert_eq!(migrate(&mut conn).unwrap(), SchemaVersions { version: 0, floor: 0 });
        assert_eq!(versions(&conn), (SCHEMA_VERSION, SCHEMA_FLOOR));
        assert_eq!(recorded(&conn), Some(SCHEMA_VERSION));
        // Running again is a no-op.
        assert_eq!(migrate(&mut conn).unwrap(), SchemaVersions { version: SCHEMA_VERSION, floor: SCHEMA_FLOOR });
    }

    #[test]
    fn floor_is_the_last_floor_raising_migration() {
        let ms = newer(&[ADDITIVE, ADDITIVE]);
        assert_eq!(floor_at(&ms, SCHEMA_VERSION + 2), SCHEMA_FLOOR);
        let ms = newer(&[ADDITIVE, BREAKING, ADDITIVE]);
        assert_eq!(floor_at(&ms, SCHEMA_VERSION + 1), SCHEMA_FLOOR);
        assert_eq!(floor_at(&ms, SCHEMA_VERSION + 3), SCHEMA_VERSION + 2);
        assert_eq!(floor_at(&ms, 0), 0);
    }

    #[test]
    fn upgrades_from_every_past_version() {
        let mut fresh = Connection::open_in_memory().unwrap();
        migrate(&mut fresh).unwrap();

        for past in 0..=SCHEMA_VERSION {
            let mut conn = Connection::open_in_memory().unwrap();
            conn.pragma_update(None, "foreign_keys", true).unwrap();
            make_pre_floor_library(&conn, past);
            if past >= 1 {
                conn.execute_batch(
                    "INSERT INTO library_info (key, value) VALUES ('uuid', 'u'), ('name', 'Old');
                     INSERT INTO books (id, uuid, title, title_sort, path, added_at, modified_at)
                     VALUES (7, 'b', 'Kept', 'Kept', 'A/Kept (7)', 't', 't');
                     INSERT INTO files (book_id, format, filename, size, added_at) VALUES (7, 'EPUB', 'k.epub', 1, 't');",
                )
                .unwrap();
            }

            assert_eq!(migrate(&mut conn).unwrap(), SchemaVersions { version: past, floor: past }, "from v{past}");
            assert_eq!(versions(&conn), (SCHEMA_VERSION, SCHEMA_FLOOR), "from v{past}");
            assert_eq!(recorded(&conn), Some(SCHEMA_VERSION), "from v{past}");
            assert_eq!(schema(&conn), schema(&fresh), "from v{past}");
            if past >= 1 {
                let kept: (String, String) = conn
                    .query_row(
                        "SELECT b.title, f.filename FROM books b JOIN files f ON f.book_id = b.id WHERE b.id = 7",
                        [],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .unwrap();
                assert_eq!(kept, ("Kept".into(), "k.epub".into()), "from v{past}");
            }
            let ok: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
            assert_eq!(ok, "ok", "from v{past}");
        }
    }

    #[test]
    fn older_app_opens_a_library_with_only_additive_changes() {
        let mut conn = Connection::open_in_memory().unwrap();
        let newer = newer(&[ADDITIVE]);
        migrate_with(&mut conn, &newer).unwrap();
        assert_eq!(versions(&conn), (SCHEMA_VERSION + 1, SCHEMA_FLOOR));

        // This build is the older app: it opens the library, runs nothing,
        // and leaves the newer schema and its versions alone.
        assert_eq!(migrate(&mut conn).unwrap(), SchemaVersions { version: SCHEMA_VERSION + 1, floor: SCHEMA_FLOOR });
        assert_eq!(versions(&conn), (SCHEMA_VERSION + 1, SCHEMA_FLOOR));
        assert_eq!(recorded(&conn), Some(SCHEMA_VERSION + 1));
        assert!(table_exists(&conn, "future_notes"));

        // The newer app takes it back unchanged.
        assert_eq!(migrate_with(&mut conn, &newer).unwrap().version, SCHEMA_VERSION + 1);
    }

    #[test]
    fn older_app_refuses_a_library_past_its_floor() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_with(&mut conn, &newer(&[ADDITIVE, BREAKING])).unwrap();
        assert_eq!(versions(&conn), (SCHEMA_VERSION + 2, SCHEMA_VERSION + 2));

        let err = migrate(&mut conn).unwrap_err();
        assert!(
            matches!(err, Error::SchemaTooNew { found, floor, supported }
                if (found, floor, supported) == (SCHEMA_VERSION + 2, SCHEMA_VERSION + 2, SCHEMA_VERSION)),
            "{err:?}"
        );
        let message = err.to_string();
        assert!(message.contains("newer Magnitide") && message.contains("Update Magnitide"), "{message}");
        // So does an app between the two, which knows the additive migration but not the breaking one.
        assert!(matches!(migrate_with(&mut conn, &newer(&[ADDITIVE])), Err(Error::SchemaTooNew { .. })));
        assert_eq!(versions(&conn), (SCHEMA_VERSION + 2, SCHEMA_VERSION + 2));
    }

    #[test]
    fn newer_app_runs_only_the_migrations_a_library_lacks() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate_with(&mut conn, &newer(&[ADDITIVE])).unwrap();
        // An older app opened it in between, which changes nothing.
        migrate(&mut conn).unwrap();
        // A newer app still: ADDITIVE isn't run twice (it would fail), BREAKING is.
        let start = migrate_with(&mut conn, &newer(&[ADDITIVE, BREAKING])).unwrap();
        assert_eq!(start, SchemaVersions { version: SCHEMA_VERSION + 1, floor: SCHEMA_FLOOR });
        assert_eq!(versions(&conn), (SCHEMA_VERSION + 2, SCHEMA_VERSION + 2));
    }

    #[test]
    fn floor_alone_is_trusted_when_the_recorded_version_is_missing_or_behind() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        conn.execute("DELETE FROM library_info WHERE key = ?", [SCHEMA_VERSION_KEY]).unwrap();
        assert_eq!(versions(&conn), (SCHEMA_VERSION, SCHEMA_FLOOR));
        // Opening records it again.
        migrate(&mut conn).unwrap();
        assert_eq!(recorded(&conn), Some(SCHEMA_VERSION));

        record_version(&conn, 1).unwrap();
        assert_eq!(versions(&conn), (SCHEMA_FLOOR, SCHEMA_FLOOR));
        migrate(&mut conn).unwrap();
        assert_eq!(recorded(&conn), Some(SCHEMA_VERSION));
    }

    #[test]
    fn schema_passes_integrity_and_foreign_key_checks() {
        let mut conn = Connection::open_in_memory().unwrap();
        migrate(&mut conn).unwrap();
        let ok: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0)).unwrap();
        assert_eq!(ok, "ok");
        let fk_problems: i64 =
            conn.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get(0)).unwrap();
        assert_eq!(fk_problems, 0);
    }
}
