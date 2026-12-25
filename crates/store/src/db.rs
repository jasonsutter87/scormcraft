//! Connection handling and schema migrations.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};

use libsql::Connection;
use tokio::sync::Mutex;

use crate::{Result, RetentionPolicy, StoreError};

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
    // 4: invitations. A member manager can add an email that has no account
    // yet; the membership is created when that email signs up. Keeps the
    // add-member answer the same whether or not the email is registered.
    r#"
    CREATE TABLE invitations (
        tenant_id   TEXT NOT NULL REFERENCES tenants(id),
        email       TEXT NOT NULL,
        role        TEXT NOT NULL,
        created_at  TEXT NOT NULL,
        PRIMARY KEY (tenant_id, email)
    );
    CREATE INDEX invitations_by_email ON invitations(email);
    "#,
    // 5: course ids are unique per tenant, not across SCORMCraft. A course id
    // comes from the document (an import keeps its file's id), so two
    // tenants can hold the same one, and a create can no longer tell a
    // caller that some other tenant has it. The three course tables are
    // rebuilt keyed by (tenant_id, id); existing rows keep their values.
    r#"
    ALTER TABLE course_slides RENAME TO old_course_slides;
    ALTER TABLE course_revisions RENAME TO old_course_revisions;
    ALTER TABLE courses RENAME TO old_courses;
    DROP INDEX courses_by_tenant;

    CREATE TABLE courses (
        tenant_id   TEXT NOT NULL REFERENCES tenants(id),
        id          TEXT NOT NULL,
        title       TEXT NOT NULL,
        revision    INTEGER NOT NULL,
        document    TEXT NOT NULL,
        created_at  TEXT NOT NULL,
        updated_at  TEXT NOT NULL,
        deleted_at  TEXT,
        PRIMARY KEY (tenant_id, id)
    );
    CREATE INDEX courses_by_tenant ON courses(tenant_id, updated_at);

    CREATE TABLE course_revisions (
        tenant_id   TEXT NOT NULL,
        course_id   TEXT NOT NULL,
        revision    INTEGER NOT NULL,
        document    TEXT NOT NULL,
        saved_by    TEXT,
        saved_at    TEXT NOT NULL,
        PRIMARY KEY (tenant_id, course_id, revision),
        FOREIGN KEY (tenant_id, course_id) REFERENCES courses(tenant_id, id)
    );

    CREATE TABLE course_slides (
        tenant_id   TEXT NOT NULL,
        course_id   TEXT NOT NULL,
        slide_id    TEXT NOT NULL,
        scene_id    TEXT NOT NULL,
        position    INTEGER NOT NULL,
        name        TEXT NOT NULL,
        kind        TEXT NOT NULL,
        PRIMARY KEY (tenant_id, course_id, slide_id),
        FOREIGN KEY (tenant_id, course_id) REFERENCES courses(tenant_id, id)
    );

    INSERT INTO courses (tenant_id, id, title, revision, document, created_at, updated_at, deleted_at)
        SELECT tenant_id, id, title, revision, document, created_at, updated_at, deleted_at FROM old_courses;
    INSERT INTO course_revisions (tenant_id, course_id, revision, document, saved_by, saved_at)
        SELECT c.tenant_id, r.course_id, r.revision, r.document, r.saved_by, r.saved_at
        FROM old_course_revisions r JOIN old_courses c ON c.id = r.course_id;
    INSERT INTO course_slides (tenant_id, course_id, slide_id, scene_id, position, name, kind)
        SELECT c.tenant_id, s.course_id, s.slide_id, s.scene_id, s.position, s.name, s.kind
        FROM old_course_slides s JOIN old_courses c ON c.id = s.course_id;

    DROP TABLE old_course_slides;
    DROP TABLE old_course_revisions;
    DROP TABLE old_courses;
    "#,
    // 6: theme packs, one row per organisation and pack id. `document` is the
    // pack JSON with its font and media paths pointing at uploaded assets;
    // the other columns are copies for listing.
    r#"
    CREATE TABLE theme_packs (
        tenant_id   TEXT NOT NULL REFERENCES tenants(id),
        id          TEXT NOT NULL,
        name        TEXT NOT NULL,
        version     TEXT NOT NULL,
        builtin     INTEGER NOT NULL DEFAULT 0,
        document    TEXT NOT NULL,
        created_at  TEXT NOT NULL,
        updated_at  TEXT NOT NULL,
        PRIMARY KEY (tenant_id, id)
    );
    "#,
    // 7: built-in theme packs an organisation deleted, so they aren't
    // installed for it again.
    r#"
    CREATE TABLE removed_builtin_packs (
        tenant_id   TEXT NOT NULL REFERENCES tenants(id),
        id          TEXT NOT NULL,
        removed_at  TEXT NOT NULL,
        PRIMARY KEY (tenant_id, id)
    );
    "#,
    // 8: review links and comments. A link lets one outside reviewer, with
    // no account, play one revision of a course and comment on it; only a
    // SHA-256 of its token is stored, as for sessions. A comment is written
    // through a link (`link_id`) or by a member (`user_id`), and a reply
    // names the comment it answers. `review_seen` is when each member last
    // looked at a course's comments, for the unread count.
    r#"
    CREATE TABLE review_links (
        id              TEXT PRIMARY KEY,
        tenant_id       TEXT NOT NULL,
        course_id       TEXT NOT NULL,
        revision        INTEGER NOT NULL,
        token_hash      TEXT NOT NULL UNIQUE,
        reviewer_name   TEXT NOT NULL,
        reviewer_email  TEXT NOT NULL,
        created_by      TEXT NOT NULL REFERENCES users(id),
        created_at      TEXT NOT NULL,
        expires_at      TEXT NOT NULL,
        revoked_at      TEXT,
        FOREIGN KEY (tenant_id, course_id) REFERENCES courses(tenant_id, id)
    );
    CREATE INDEX review_links_by_course ON review_links(tenant_id, course_id);

    CREATE TABLE review_comments (
        id              TEXT PRIMARY KEY,
        tenant_id       TEXT NOT NULL,
        course_id       TEXT NOT NULL,
        revision        INTEGER NOT NULL,
        slide_id        TEXT,
        x               REAL,
        y               REAL,
        parent_id       TEXT REFERENCES review_comments(id),
        link_id         TEXT REFERENCES review_links(id),
        user_id         TEXT REFERENCES users(id),
        author_name     TEXT NOT NULL,
        body            TEXT NOT NULL,
        created_at      TEXT NOT NULL,
        resolved_at     TEXT,
        FOREIGN KEY (tenant_id, course_id) REFERENCES courses(tenant_id, id)
    );
    CREATE INDEX review_comments_by_course ON review_comments(tenant_id, course_id, created_at);

    CREATE TABLE review_seen (
        tenant_id   TEXT NOT NULL,
        course_id   TEXT NOT NULL,
        user_id     TEXT NOT NULL REFERENCES users(id),
        seen_at     TEXT NOT NULL,
        PRIMARY KEY (tenant_id, course_id, user_id)
    );
    "#,
    // 9: an invitation is accepted with a link, not by signing up with its
    // email: SCORMCraft doesn't verify email addresses, so whoever registered an
    // invited address first used to join. The link's token is kept hashed.
    // Invitations from before have no token and can't be accepted: send
    // them again.
    r#"
    ALTER TABLE invitations ADD COLUMN token_hash TEXT;
    CREATE UNIQUE INDEX invitations_by_token ON invitations(token_hash);
    "#,
    // 10: a member's access can be turned off and on again without taking
    // them out: `suspended_at` is when it was turned off, NULL while on. A
    // member whose access is off keeps their role but can't use the
    // organisation.
    r#"
    ALTER TABLE memberships ADD COLUMN suspended_at TEXT;
    "#,
    // 11: billing (no longer used: kept so existing databases keep their data), one row per organisation that has started paying: its
    // payment provider customer and subscription, as the provider last
    // reported them. No card details: the provider keeps those.
    r#"
    CREATE TABLE billing (
        tenant_id       TEXT PRIMARY KEY REFERENCES tenants(id),
        customer_id     TEXT UNIQUE,
        subscription_id TEXT,
        item_id         TEXT,
        price_key       TEXT,
        status          TEXT,
        seats           INTEGER,
        period_end      TEXT,
        trial_end       TEXT,
        updated_at      TEXT NOT NULL
    );
    "#,
    // 12: what an organisation's saved documents take, for its storage quota
    // (kept as a running total: summing the documents themselves would read
    // every one), and a label a revision can carry, which keeps it from
    // being pruned (see `RetentionPolicy`).
    r#"
    ALTER TABLE course_revisions ADD COLUMN label TEXT;
    CREATE TABLE tenant_doc_bytes (
        tenant_id   TEXT PRIMARY KEY,
        bytes       INTEGER NOT NULL
    );
    INSERT INTO tenant_doc_bytes (tenant_id, bytes)
        SELECT tenant_id, SUM(length(CAST(document AS BLOB))) FROM course_revisions GROUP BY tenant_id;
    "#,
    // 13: the size of each theme pack's document, for the storage quota and
    // the limit on an organisation's packs. The index holds all that listing
    // versions and adding up sizes needs, so neither reads a document.
    r#"
    ALTER TABLE theme_packs ADD COLUMN bytes INTEGER NOT NULL DEFAULT 0;
    UPDATE theme_packs SET bytes = length(CAST(document AS BLOB));
    CREATE INDEX theme_packs_summary ON theme_packs (tenant_id, builtin, bytes, id, version);
    "#,
    // 14: review workflow. A reaction is one person's (`reactor`: `u:` and a
    // member's id, or `l:` and a review link's id) pick from a fixed set on
    // one comment. A slide's approval is where it stands in review, with a
    // fingerprint of the slide as it was then, so an edit after approval can
    // be told from the slide that was approved. Neither is part of a course
    // document, so neither reaches an export.
    r#"
    CREATE TABLE review_reactions (
        tenant_id   TEXT NOT NULL,
        course_id   TEXT NOT NULL,
        comment_id  TEXT NOT NULL REFERENCES review_comments(id),
        reactor     TEXT NOT NULL,
        reaction    TEXT NOT NULL,
        created_at  TEXT NOT NULL,
        PRIMARY KEY (comment_id, reactor, reaction)
    );
    CREATE INDEX review_reactions_by_course ON review_reactions(tenant_id, course_id);

    CREATE TABLE slide_approvals (
        tenant_id    TEXT NOT NULL,
        course_id    TEXT NOT NULL,
        slide_id     TEXT NOT NULL,
        status       TEXT NOT NULL,
        fingerprint  TEXT NOT NULL,
        set_by       TEXT REFERENCES users(id),
        set_by_name  TEXT NOT NULL,
        set_at       TEXT NOT NULL,
        PRIMARY KEY (tenant_id, course_id, slide_id),
        FOREIGN KEY (tenant_id, course_id) REFERENCES courses(tenant_id, id)
    );
    "#,
    // Courses shared by link: one address for each, showing one revision.
    r#"
    CREATE TABLE course_publications (
        tenant_id     TEXT NOT NULL,
        course_id     TEXT NOT NULL,
        revision      INTEGER NOT NULL,
        token         TEXT NOT NULL UNIQUE,
        published_by  TEXT NOT NULL REFERENCES users(id),
        published_at  TEXT NOT NULL,
        PRIMARY KEY (tenant_id, course_id),
        FOREIGN KEY (tenant_id, course_id) REFERENCES courses(tenant_id, id)
    );
    -- The files each published version uses, so that giving one out, or
    -- deleting it, doesn't mean reading the course.
    CREATE TABLE publication_media (
        tenant_id     TEXT NOT NULL,
        course_id     TEXT NOT NULL,
        path          TEXT NOT NULL,
        PRIMARY KEY (tenant_id, path, course_id),
        FOREIGN KEY (tenant_id, course_id) REFERENCES course_publications(tenant_id, course_id) ON DELETE CASCADE
    );
    CREATE INDEX publication_media_by_course ON publication_media(tenant_id, course_id);
    "#,
    // LTI 1.3: the LMSs an organisation has registered, sign-ins under way,
    // learners taking a course, and where each of them stands. A learner has
    // no account here: they are the LMS's id for them, on one link in it.
    r#"
    CREATE TABLE lti_platforms (
        id           TEXT PRIMARY KEY,
        tenant_id    TEXT NOT NULL REFERENCES tenants(id),
        name         TEXT NOT NULL,
        issuer       TEXT NOT NULL,
        client_id    TEXT NOT NULL,
        deployments  TEXT NOT NULL,
        login_url    TEXT NOT NULL,
        keys_url     TEXT NOT NULL,
        created_at   TEXT NOT NULL
    );
    CREATE INDEX lti_platforms_by_tenant ON lti_platforms(tenant_id);
    -- A sign-in is answered once, then gone.
    CREATE TABLE lti_logins (
        state_hash   TEXT PRIMARY KEY,
        platform_id  TEXT NOT NULL REFERENCES lti_platforms(id) ON DELETE CASCADE,
        nonce        TEXT NOT NULL,
        request      TEXT NOT NULL,
        expires_at   TEXT NOT NULL
    );
    CREATE INDEX lti_logins_by_expiry ON lti_logins(expires_at);
    CREATE TABLE lti_sessions (
        token_hash     TEXT PRIMARY KEY,
        platform_id    TEXT NOT NULL REFERENCES lti_platforms(id) ON DELETE CASCADE,
        tenant_id      TEXT NOT NULL,
        course_id      TEXT NOT NULL,
        deployment     TEXT NOT NULL,
        resource_link  TEXT NOT NULL,
        learner        TEXT,
        name           TEXT,
        instructor     INTEGER NOT NULL,
        context        TEXT,
        context_title  TEXT,
        expires_at     TEXT NOT NULL,
        FOREIGN KEY (tenant_id, course_id) REFERENCES courses(tenant_id, id)
    );
    CREATE INDEX lti_sessions_by_platform ON lti_sessions(platform_id);
    CREATE INDEX lti_sessions_by_expiry ON lti_sessions(expires_at);
    CREATE TABLE lti_progress (
        platform_id    TEXT NOT NULL REFERENCES lti_platforms(id) ON DELETE CASCADE,
        deployment     TEXT NOT NULL,
        resource_link  TEXT NOT NULL,
        learner        TEXT NOT NULL,
        tenant_id      TEXT NOT NULL,
        course_id      TEXT NOT NULL,
        state          TEXT NOT NULL,
        completed      INTEGER NOT NULL,
        passed         INTEGER,
        score          REAL,
        updated_at     TEXT NOT NULL,
        PRIMARY KEY (platform_id, deployment, resource_link, learner, course_id),
        FOREIGN KEY (tenant_id, course_id) REFERENCES courses(tenant_id, id)
    );
    "#,
    // LTI 1.3: what an LMS is asked for and sent. `lti_keys` holds the one key
    // this server signs with; `lti_links` what the LMS offers for each link;
    // `lti_grades` each learner's best result, and whether the LMS has it.
    r#"
    ALTER TABLE lti_platforms ADD COLUMN token_url TEXT NOT NULL DEFAULT '';
    ALTER TABLE lti_platforms ADD COLUMN token_audience TEXT NOT NULL DEFAULT '';
    ALTER TABLE lti_progress ADD COLUMN name TEXT;
    ALTER TABLE lti_progress ADD COLUMN instructor INTEGER NOT NULL DEFAULT 0;
    CREATE TABLE lti_keys (
        id          INTEGER PRIMARY KEY CHECK (id = 1),
        pkcs8       BLOB NOT NULL,
        created_at  TEXT NOT NULL
    );
    CREATE TABLE lti_links (
        id             TEXT PRIMARY KEY,
        platform_id    TEXT NOT NULL REFERENCES lti_platforms(id) ON DELETE CASCADE,
        deployment     TEXT NOT NULL,
        resource_link  TEXT NOT NULL,
        tenant_id      TEXT NOT NULL,
        course_id      TEXT NOT NULL,
        context_title  TEXT,
        gradebook      TEXT,
        class_list     TEXT,
        opened_at      TEXT NOT NULL,
        UNIQUE (platform_id, deployment, resource_link, course_id),
        FOREIGN KEY (tenant_id, course_id) REFERENCES courses(tenant_id, id)
    );
    CREATE TABLE lti_grades (
        link_id      TEXT NOT NULL REFERENCES lti_links(id) ON DELETE CASCADE,
        learner      TEXT NOT NULL,
        -- 0 to 100; null for a course that scores nothing.
        score        REAL,
        -- Milliseconds since 1970, later for each change: the LMS refuses a
        -- result older than the one it has.
        changed_at   INTEGER NOT NULL,
        sent_at      INTEGER,
        attempts     INTEGER NOT NULL DEFAULT 0,
        -- Null once it is sent, or given up on.
        next_try_at  INTEGER,
        error        TEXT,
        PRIMARY KEY (link_id, learner)
    );
    CREATE INDEX lti_grades_due ON lti_grades(next_try_at) WHERE next_try_at IS NOT NULL;
    "#,
    // Whether the version learners see scores anything; null if it was
    // published before this was noted.
    r#"
    ALTER TABLE course_publications ADD COLUMN scored INTEGER;
    "#,
    // A key of its own for each LMS: with one for all of them, an organisation
    // could have the server sign what another's LMS would believe. And what
    // learners from LMSs take, as a running total like `tenant_doc_bytes`.
    // Triggers keep it, as rows also go with their LMS.
    r#"
    DROP TABLE lti_keys;
    CREATE TABLE lti_platform_keys (
        platform_id  TEXT PRIMARY KEY REFERENCES lti_platforms(id) ON DELETE CASCADE,
        pkcs8        BLOB NOT NULL,
        created_at   TEXT NOT NULL
    );
    CREATE TABLE tenant_lti_bytes (
        tenant_id   TEXT PRIMARY KEY,
        bytes       INTEGER NOT NULL
    );
    INSERT INTO tenant_lti_bytes (tenant_id, bytes) SELECT tenant_id, SUM(n) FROM (
        SELECT tenant_id, 300 + length(t.state) + length(t.learner) + length(t.deployment) + length(t.resource_link) + length(COALESCE(t.name, '')) AS n FROM lti_progress t
        UNION ALL
        SELECT tenant_id, 300 + length(t.deployment) + length(t.resource_link) + length(COALESCE(t.context_title, '')) + length(COALESCE(t.gradebook, '')) + length(COALESCE(t.class_list, '')) AS n FROM lti_links t
        UNION ALL
        SELECT tenant_id, 400 + length(t.deployment) + length(t.resource_link) + length(COALESCE(t.learner, '')) + length(COALESCE(t.name, '')) + length(COALESCE(t.context, '')) + length(COALESCE(t.context_title, '')) AS n FROM lti_sessions t
    ) GROUP BY tenant_id;
    CREATE TRIGGER lti_progress_added AFTER INSERT ON lti_progress BEGIN
        INSERT INTO tenant_lti_bytes (tenant_id, bytes) VALUES (NEW.tenant_id, 300 + length(NEW.state) + length(NEW.learner) + length(NEW.deployment) + length(NEW.resource_link) + length(COALESCE(NEW.name, '')))
            ON CONFLICT (tenant_id) DO UPDATE SET bytes = bytes + excluded.bytes;
    END;
    CREATE TRIGGER lti_progress_changed AFTER UPDATE ON lti_progress BEGIN
        UPDATE tenant_lti_bytes SET bytes = bytes + (300 + length(NEW.state) + length(NEW.learner) + length(NEW.deployment) + length(NEW.resource_link) + length(COALESCE(NEW.name, ''))) - (300 + length(OLD.state) + length(OLD.learner) + length(OLD.deployment) + length(OLD.resource_link) + length(COALESCE(OLD.name, ''))) WHERE tenant_id = NEW.tenant_id;
    END;
    CREATE TRIGGER lti_progress_removed AFTER DELETE ON lti_progress BEGIN
        UPDATE tenant_lti_bytes SET bytes = bytes - (300 + length(OLD.state) + length(OLD.learner) + length(OLD.deployment) + length(OLD.resource_link) + length(COALESCE(OLD.name, ''))) WHERE tenant_id = OLD.tenant_id;
    END;
    CREATE TRIGGER lti_links_added AFTER INSERT ON lti_links BEGIN
        INSERT INTO tenant_lti_bytes (tenant_id, bytes) VALUES (NEW.tenant_id, 300 + length(NEW.deployment) + length(NEW.resource_link) + length(COALESCE(NEW.context_title, '')) + length(COALESCE(NEW.gradebook, '')) + length(COALESCE(NEW.class_list, '')))
            ON CONFLICT (tenant_id) DO UPDATE SET bytes = bytes + excluded.bytes;
    END;
    CREATE TRIGGER lti_links_changed AFTER UPDATE ON lti_links BEGIN
        UPDATE tenant_lti_bytes SET bytes = bytes + (300 + length(NEW.deployment) + length(NEW.resource_link) + length(COALESCE(NEW.context_title, '')) + length(COALESCE(NEW.gradebook, '')) + length(COALESCE(NEW.class_list, ''))) - (300 + length(OLD.deployment) + length(OLD.resource_link) + length(COALESCE(OLD.context_title, '')) + length(COALESCE(OLD.gradebook, '')) + length(COALESCE(OLD.class_list, ''))) WHERE tenant_id = NEW.tenant_id;
    END;
    CREATE TRIGGER lti_links_removed AFTER DELETE ON lti_links BEGIN
        UPDATE tenant_lti_bytes SET bytes = bytes - (300 + length(OLD.deployment) + length(OLD.resource_link) + length(COALESCE(OLD.context_title, '')) + length(COALESCE(OLD.gradebook, '')) + length(COALESCE(OLD.class_list, ''))) WHERE tenant_id = OLD.tenant_id;
    END;
    CREATE TRIGGER lti_sessions_added AFTER INSERT ON lti_sessions BEGIN
        INSERT INTO tenant_lti_bytes (tenant_id, bytes) VALUES (NEW.tenant_id, 400 + length(NEW.deployment) + length(NEW.resource_link) + length(COALESCE(NEW.learner, '')) + length(COALESCE(NEW.name, '')) + length(COALESCE(NEW.context, '')) + length(COALESCE(NEW.context_title, '')))
            ON CONFLICT (tenant_id) DO UPDATE SET bytes = bytes + excluded.bytes;
    END;
    CREATE TRIGGER lti_sessions_changed AFTER UPDATE ON lti_sessions BEGIN
        UPDATE tenant_lti_bytes SET bytes = bytes + (400 + length(NEW.deployment) + length(NEW.resource_link) + length(COALESCE(NEW.learner, '')) + length(COALESCE(NEW.name, '')) + length(COALESCE(NEW.context, '')) + length(COALESCE(NEW.context_title, ''))) - (400 + length(OLD.deployment) + length(OLD.resource_link) + length(COALESCE(OLD.learner, '')) + length(COALESCE(OLD.name, '')) + length(COALESCE(OLD.context, '')) + length(COALESCE(OLD.context_title, ''))) WHERE tenant_id = NEW.tenant_id;
    END;
    CREATE TRIGGER lti_sessions_removed AFTER DELETE ON lti_sessions BEGIN
        UPDATE tenant_lti_bytes SET bytes = bytes - (400 + length(OLD.deployment) + length(OLD.resource_link) + length(COALESCE(OLD.learner, '')) + length(COALESCE(OLD.name, '')) + length(COALESCE(OLD.context, '')) + length(COALESCE(OLD.context_title, ''))) WHERE tenant_id = OLD.tenant_id;
    END;
    "#,
];

/// A libSQL database with SCORMCraft's schema applied.
#[derive(Clone)]
pub struct Database {
    // One connection, serialised: SQLite allows one writer, and this keeps
    // transactions from interleaving. Revisit for a hosted backend.
    conn: Arc<Mutex<Connection>>,
    /// Bytes an organisation may store (media, imports, revisions); 0 is no limit.
    quota: Arc<AtomicU64>,
    retention: Arc<StdMutex<RetentionPolicy>>,
    /// Bytes promised to uploads still being written, per organisation, so
    /// that concurrent uploads cannot each take the same room.
    pub(crate) reserved: Arc<StdMutex<std::collections::HashMap<String, u64>>>,
    /// Serialises the check-and-reserve step.
    pub(crate) reserve_gate: Arc<Mutex<()>>,
}

impl Database {
    /// Open a database and apply pending migrations.
    ///
    /// `url` is a SQLite file path or `:memory:`. Hosted databases
    /// (`libsql://`, `https://`) are refused: the hosted client was removed
    /// because it carried an outdated TLS stack. `_auth_token` is ignored and
    /// kept only so callers don't change.
    pub async fn open(url: &str, _auth_token: Option<String>) -> Result<Self> {
        if url.contains("://") {
            return Err(StoreError::Unsupported("hosted databases are not supported: SCORMCRAFT_DB must be a SQLite file path"));
        }
        let db = libsql::Builder::new_local(url).build().await?;
        let conn = db.connect()?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;").await?;
        let this = Self {
            conn: Arc::new(Mutex::new(conn)),
            quota: Arc::default(),
            retention: Arc::new(StdMutex::new(RetentionPolicy::default())),
            reserved: Arc::default(),
            reserve_gate: Arc::default(),
        };
        this.migrate().await?;
        Ok(this)
    }

    /// A fresh in-memory database, for tests.
    pub async fn in_memory() -> Result<Self> {
        Self::open(":memory:", None).await
    }

    /// Limit what one organisation may store, in bytes (0: no limit, the
    /// default). Checked when a file is stored and when a course is saved.
    pub fn set_storage_quota(&self, bytes: u64) {
        self.quota.store(bytes, Ordering::Relaxed);
    }

    pub fn storage_quota(&self) -> u64 {
        self.quota.load(Ordering::Relaxed)
    }

    /// Which saved revisions are kept (see [`RetentionPolicy`]).
    pub fn set_retention(&self, policy: RetentionPolicy) {
        *self.retention.lock().unwrap_or_else(|e| e.into_inner()) = policy;
    }

    pub fn retention(&self) -> RetentionPolicy {
        *self.retention.lock().unwrap_or_else(|e| e.into_inner())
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
                "database schema version {applied} is newer than this build's {}; run a newer SCORMCraft",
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

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn hosted_database_urls_are_refused() {
        for url in ["libsql://example.turso.io", "https://example.turso.io", "http://127.0.0.1:8080"] {
            assert!(matches!(Database::open(url, Some("t".into())).await, Err(StoreError::Unsupported(_))), "{url}");
        }
    }

    use super::*;
    use crate::CourseStore;

    /// Migration 5 rebuilds the course tables; data written under the old
    /// schema must come through it.
    #[tokio::test]
    async fn per_tenant_course_ids_keep_existing_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        let path = path.to_str().unwrap();
        let t = "00000000-0000-4000-8000-0000000000aa";
        let c = "00000001-0000-4000-8000-000000000000";
        let doc = serde_json::json!({
            "id": c,
            "metadata": { "title": { "en": "Old" } },
            "scenes": [{ "id": "00000002-0000-4000-8000-000000000000", "name": "S", "slides": [
                { "id": "00000003-0000-4000-8000-000000000000", "name": "One", "type": "content" }
            ]}]
        })
        .to_string();
        {
            let raw = libsql::Builder::new_local(path).build().await.unwrap();
            let conn = raw.connect().unwrap();
            conn.execute_batch("PRAGMA foreign_keys = ON;").await.unwrap();
            for (i, sql) in MIGRATIONS[..3].iter().enumerate() {
                conn.execute_batch(sql).await.unwrap();
                conn.execute_batch(&format!("PRAGMA user_version = {}", i + 1)).await.unwrap();
            }
            let at = "2026-01-01T00:00:00+00:00";
            conn.execute("INSERT INTO tenants VALUES (?1, 'Acme', 'acme', ?2)", [t, at]).await.unwrap();
            conn.execute(
                "INSERT INTO courses VALUES (?1, ?2, 'Old', 2, ?3, ?4, ?4, NULL)",
                [c, t, doc.as_str(), at],
            )
            .await
            .unwrap();
            for rev in ["1", "2"] {
                conn.execute("INSERT INTO course_revisions VALUES (?1, ?2, ?3, NULL, ?4)", [c, rev, doc.as_str(), at])
                    .await
                    .unwrap();
            }
            conn.execute(
                "INSERT INTO course_slides VALUES (?1, '00000003-0000-4000-8000-000000000000', '00000002-0000-4000-8000-000000000000', 0, 'One', 'content')",
                [c],
            )
            .await
            .unwrap();
        }
        let db = Database::open(path, None).await.unwrap();
        let tenant = scormcraft_core::Id::try_from(t.to_owned()).unwrap();
        let course = scormcraft_core::Id::try_from(c.to_owned()).unwrap();
        let rec = db.get_course(&tenant, &course).await.unwrap();
        assert_eq!((rec.revision, rec.course.metadata.title.get("en")), (2, Some("Old")));
        assert_eq!(db.list_revisions(&tenant, &course).await.unwrap().len(), 2);
        assert_eq!(db.slide_index(&tenant, &course).await.unwrap()[0].name, "One");
        assert_eq!(db.list_courses(&tenant).await.unwrap()[0].slide_count, 1);
        // The old tables are gone and foreign keys still hold.
        let conn = db.conn().await;
        let mut rows = conn.query("SELECT COUNT(*) FROM sqlite_master WHERE name LIKE 'old_%'", ()).await.unwrap();
        assert_eq!(rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(), 0);
        drop(rows);
        let mut rows = conn.query("PRAGMA foreign_key_check", ()).await.unwrap();
        assert!(rows.next().await.unwrap().is_none(), "foreign key violations after migrating");
    }
}
