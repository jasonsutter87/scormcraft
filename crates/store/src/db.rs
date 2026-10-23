//! Connection handling and schema migrations.

use std::sync::Arc;

use libsql::Connection;
use tokio::sync::Mutex;

use crate::{Result, StoreError};

/// Ordered schema migrations. Append only: a shipped migration never changes.
/// The applied count is tracked in SQLite's `user_version`; a database whose
/// count is higher than this list was written by a newer build and is refused.
///
/// To change the schema, append a migration with a comment saying what it is
/// for. Keep it valid SQLite and libSQL, and make it upgrade existing rows
/// (as migration 3 fills `assets.path`) rather than assume an empty table.
///
/// Columns whose names mislead, kept because the migrations shipped:
/// `assets.kind` holds the file extension (`png`), not the asset type; the
/// asset type and everything else about an asset live in the
/// `assets.metadata` JSON, which is what reads use. `course_slides.kind` is
/// the slide's `type` tag (`quiz-pool`).
const MIGRATIONS: &[&str] = &[
    // 1: tenants, courses with revision history, slide index, assets.
    r#"
    CREATE TABLE tenants (
        id          TEXT PRIMARY KEY,
        name        TEXT NOT NULL,
        slug        TEXT NOT NULL UNIQUE,
        created_at  TEXT NOT NULL
    );

    CREATE TABLE courses (
        id          TEXT PRIMARY KEY,
        tenant_id   TEXT NOT NULL REFERENCES tenants(id),
        title       TEXT NOT NULL,
        revision    INTEGER NOT NULL,
        document    TEXT NOT NULL,
        created_at  TEXT NOT NULL,
        updated_at  TEXT NOT NULL,
        deleted_at  TEXT
    );
    CREATE INDEX courses_by_tenant ON courses(tenant_id, updated_at);

    -- Every saved document, so any revision can be inspected or restored.
    CREATE TABLE course_revisions (
        course_id   TEXT NOT NULL REFERENCES courses(id),
        revision    INTEGER NOT NULL,
        document    TEXT NOT NULL,
        saved_by    TEXT,
        saved_at    TEXT NOT NULL,
        PRIMARY KEY (course_id, revision)
    );

    -- Denormalised slide list for the latest revision: menus, search and
    -- listings without parsing documents.
    CREATE TABLE course_slides (
        course_id   TEXT NOT NULL REFERENCES courses(id),
        slide_id    TEXT NOT NULL,
        scene_id    TEXT NOT NULL,
        position    INTEGER NOT NULL,
        name        TEXT NOT NULL,
        kind        TEXT NOT NULL,
        PRIMARY KEY (course_id, slide_id)
    );

    CREATE TABLE assets (
        id          TEXT PRIMARY KEY,
        tenant_id   TEXT NOT NULL REFERENCES tenants(id),
        name        TEXT NOT NULL,
        kind        TEXT NOT NULL,
        mime_type   TEXT NOT NULL,
        size        INTEGER NOT NULL,
        blob_key    TEXT NOT NULL,
        metadata    TEXT NOT NULL,
        created_at  TEXT NOT NULL
    );
    CREATE INDEX assets_by_tenant ON assets(tenant_id, created_at);
    "#,
    // 2: users, tenant memberships, login sessions.
    r#"
    CREATE TABLE users (
        id              TEXT PRIMARY KEY,
        email           TEXT NOT NULL UNIQUE,
        name            TEXT NOT NULL,
        password_hash   TEXT NOT NULL,
        created_at      TEXT NOT NULL
    );

    CREATE TABLE memberships (
        tenant_id   TEXT NOT NULL REFERENCES tenants(id),
        user_id     TEXT NOT NULL REFERENCES users(id),
        role        TEXT NOT NULL,
        created_at  TEXT NOT NULL,
        PRIMARY KEY (tenant_id, user_id)
    );
    CREATE INDEX memberships_by_user ON memberships(user_id);

    -- Only a SHA-256 of each token is stored.
    CREATE TABLE sessions (
        token_hash  TEXT PRIMARY KEY,
        user_id     TEXT NOT NULL REFERENCES users(id),
        created_at  TEXT NOT NULL,
        expires_at  TEXT NOT NULL
    );
    CREATE INDEX sessions_by_user ON sessions(user_id);
    "#,
    // 3: look assets up by their bundle path (`media/<id>.png`), which is
    // how courses refer to them.
    r#"
    ALTER TABLE assets ADD COLUMN path TEXT;
    UPDATE assets SET path = json_extract(metadata, '$.path');
    CREATE UNIQUE INDEX assets_by_path ON assets(tenant_id, path);
    "#,
];

/// A libSQL database with Podium's schema applied.
#[derive(Clone)]
pub struct Database {
    // One connection, serialised: SQLite allows one writer, and this keeps
    // transactions from interleaving. Revisit for a hosted backend.
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    /// Open a database and apply pending migrations.
    ///
    /// `url` is a file path, `:memory:`, or a `libsql://` / `https://` URL
    /// for a hosted libSQL server (which also needs `auth_token`).
    pub async fn open(url: &str, auth_token: Option<String>) -> Result<Self> {
        let db = if url.starts_with("libsql://") || url.starts_with("https://") {
            libsql::Builder::new_remote(url.to_owned(), auth_token.unwrap_or_default()).build().await?
        } else {
            libsql::Builder::new_local(url).build().await?
        };
        let conn = db.connect()?;
        // Local files only: a hosted database keeps its own settings, so
        // foreign keys are not switched on here for it.
        if !url.contains("://") {
            conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;").await?;
        }
        let this = Self { conn: Arc::new(Mutex::new(conn)) };
        this.migrate().await?;
        Ok(this)
    }

    /// A fresh in-memory database, for tests.
    pub async fn in_memory() -> Result<Self> {
        Self::open(":memory:", None).await
    }

    pub(crate) async fn conn(&self) -> tokio::sync::MutexGuard<'_, Connection> {
        self.conn.lock().await
    }

    async fn migrate(&self) -> Result<()> {
        let conn = self.conn().await;
        let mut rows = conn.query("PRAGMA user_version", ()).await?;
        let applied: usize = match rows.next().await? {
            Some(r) => r.get::<i64>(0)? as usize,
            None => 0,
        };
        drop(rows);
        if applied > MIGRATIONS.len() {
            return Err(StoreError::Corrupt(format!(
                "database schema version {applied} is newer than this build's {}; run a newer Podium",
                MIGRATIONS.len()
            )));
        }
        for (i, sql) in MIGRATIONS.iter().enumerate().skip(applied) {
            let tx = conn.transaction().await?;
            tx.execute_batch(sql).await?;
            tx.execute_batch(&format!("PRAGMA user_version = {}", i + 1)).await?;
            tx.commit().await?;
        }
        Ok(())
    }
}
