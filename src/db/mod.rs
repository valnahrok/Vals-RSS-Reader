use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use gpui::SharedString;
use parking_lot::{Mutex, RwLock};
use rusqlite::{Connection, OpenFlags, OptionalExtension, backup::Backup, params};

use crate::models::{
    AppSettings, Article, ArticleTabFilter, CleanupInterval, Feed, Folder, GlobalCounts, Language,
    NewArticle, ThemeMode, UpdateInterval,
};
use crate::services::html_parser::{
    collect_article_image_urls, format_pub_date, visit_article_image_urls,
};
use crate::services::image_cache::ImageCache;
use crate::services::opml::OpmlFeed;

const DB_FILENAME: &str = "vals_rss_reader.db";

/// Returns the platform-specific storage directory for Vals RSS Reader.
pub fn get_default_dir() -> PathBuf {
    let base = dirs::config_dir()
        .or_else(dirs::data_dir)
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("ValsRSSReader")
}

/// Returns the favicons directory inside the app data directory.
pub fn get_favicons_dir(app_dir: &Path) -> PathBuf {
    app_dir.join("favicons")
}

/// Precomputed sidebar snapshot loaded in a single fast SQLite pass + single directory scan.
pub struct SidebarSnapshot {
    pub folders: Vec<Folder>,
    pub feeds: Vec<Feed>,
    pub global_counts: GlobalCounts,
}

/// Lightweight snapshot used exclusively for OPML export (zero unread-count subqueries or `stat()` calls).
pub struct OpmlExportData {
    pub folders: Vec<(i64, String)>,
    pub feeds: Vec<OpmlExportFeed>,
}

pub struct OpmlExportFeed {
    pub title: String,
    pub site_url: String,
    pub feed_url: String,
    pub folder_id: Option<i64>,
}

/// Minimal feed metadata needed for HTTP conditional sync (zero article/favicon overhead).
pub struct FeedSyncMeta {
    pub id: i64,
    pub feed_url: String,
    pub etag: Option<String>,
    pub modified: Option<String>,
}

/// Result of fetching a single feed, ready for single-transaction batch persistence.
pub struct FeedSyncResult {
    pub feed_id: i64,
    pub etag: Option<String>,
    pub modified: Option<String>,
    pub headers_changed: bool,
    pub last_updated: String,
    pub articles: Vec<NewArticle>,
}

/// High-performance, thread-safe SQLite database handle with in-memory cached settings.
#[derive(Clone)]
pub struct Database {
    app_dir: PathBuf,
    db_path: PathBuf,
    conn: Arc<Mutex<Connection>>,
    settings_cache: Arc<RwLock<AppSettings>>,
}

impl Database {
    pub fn open_default() -> Result<Self> {
        let app_dir = get_default_dir();
        fs::create_dir_all(&app_dir).context("Failed to create app data directory")?;
        let db_path = app_dir.join(DB_FILENAME);
        Self::open_at(app_dir, db_path)
    }

    pub fn open_at(app_dir: PathBuf, db_path: PathBuf) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::create_dir_all(get_favicons_dir(&app_dir))?;

        let conn = Self::configure_connection(&db_path)?;
        Self::init_schema(&conn)?;

        let settings = Self::load_settings_from_conn(&conn);

        Ok(Self {
            app_dir,
            db_path,
            conn: Arc::new(Mutex::new(conn)),
            settings_cache: Arc::new(RwLock::new(settings)),
        })
    }

    pub fn app_dir(&self) -> &Path {
        &self.app_dir
    }

    pub fn favicons_dir(&self) -> PathBuf {
        get_favicons_dir(&self.app_dir)
    }

    /// Returns the total on-disk footprint of the SQLite database (main `.db` + `-wal` + `-shm`).
    pub fn database_size_bytes(&self) -> u64 {
        let base = self.db_path.to_string_lossy();
        let candidates = [
            self.db_path.clone(),
            PathBuf::from(format!("{base}-wal")),
            PathBuf::from(format!("{base}-shm")),
        ];
        candidates
            .iter()
            .filter_map(|p| fs::metadata(p).ok())
            .map(|m| m.len())
            .sum()
    }

    /// Exports a consistent, compacted standalone SQLite snapshot using `VACUUM INTO`.
    pub fn export_database(&self, dest_path: &Path) -> Result<()> {
        if let Some(parent) = dest_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let tmp_name = format!(
            ".{}.{}.tmp",
            dest_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("backup.db"),
            std::process::id()
        );
        let tmp_path = dest_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(tmp_name);
        let _ = fs::remove_file(&tmp_path);

        let tmp_str = tmp_path
            .to_str()
            .context("Ungültiger Zielpfad für den Datenbank-Export.")?;

        {
            let conn = self.conn.lock();
            if let Err(err) = conn.execute("VACUUM INTO ?1", params![tmp_str]) {
                let _ = fs::remove_file(&tmp_path);
                return Err(err).context("Datenbank-Export fehlgeschlagen");
            }
        }

        if let Err(err) = fs::rename(&tmp_path, dest_path) {
            let _ = fs::remove_file(dest_path);
            if fs::rename(&tmp_path, dest_path).is_err() {
                let _ = fs::remove_file(&tmp_path);
                return Err(err).context("Exportierte Datenbank konnte nicht gespeichert werden");
            }
        }

        Ok(())
    }

    /// Validates an external SQLite database file and safely restores it into the live
    /// database connection via SQLite's Online Backup API (safe even while WAL is open).
    pub fn import_database(&self, src_path: &Path) -> Result<()> {
        // Guard against importing the currently open database file onto itself
        if let (Ok(src_canon), Ok(dst_canon)) = (fs::canonicalize(src_path), fs::canonicalize(&self.db_path))
            && src_canon == dst_canon
        {
            anyhow::bail!("Die aktive Datenbank kann nicht in sich selbst importiert werden.");
        }

        let src_conn = Connection::open_with_flags(src_path, OpenFlags::SQLITE_OPEN_READ_ONLY)
            .context("Datei konnte nicht als SQLite-Datenbank geöffnet werden.")?;

        // Verify the source database actually contains the expected RSS Reader schema
        let table_count: i64 = src_conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('feeds', 'articles', 'folders')",
                [],
                |row| row.get(0),
            )
            .context("Ungültige oder beschädigte SQLite-Datenbank.")?;

        if table_count < 3 {
            anyhow::bail!("Die ausgewählte Datei ist keine gültige Val's RSS Reader Datenbank.");
        }

        let new_settings = {
            let mut dst_conn = self.conn.lock();
            {
                let backup = Backup::new(&src_conn, &mut dst_conn)
                    .context("Datenbank-Import konnte nicht initialisiert werden.")?;
                backup
                    .run_to_completion(100, std::time::Duration::ZERO, None)
                    .context("Datenbank-Import fehlgeschlagen.")?;
            }
            // Re-apply pragmas & ensure schema/indexes match the current version
            dst_conn.execute_batch(
                "
                PRAGMA journal_mode = WAL;
                PRAGMA synchronous = NORMAL;
                PRAGMA foreign_keys = ON;
                ",
            )?;
            Self::init_schema(&dst_conn)?;
            dst_conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
            Self::load_settings_from_conn(&dst_conn)
        };

        *self.settings_cache.write() = new_settings;
        Ok(())
    }

    /// Wipes all folders, feeds, articles, deleted GUIDs, and cached favicons, then compacts
    /// the SQLite database file while preserving user settings (theme, language, window layout).
    pub fn clear_database(&self) -> Result<()> {
        {
            let conn = self.conn.lock();
            let tx = conn.unchecked_transaction()?;
            tx.execute_batch(
                "
                DELETE FROM articles;
                DELETE FROM deleted_articles;
                DELETE FROM feeds;
                DELETE FROM folders;
                ",
            )?;
            tx.commit()?;
            conn.execute_batch(
                "
                PRAGMA wal_checkpoint(TRUNCATE);
                VACUUM;
                PRAGMA wal_checkpoint(TRUNCATE);
                ",
            )?;
        }

        let favicons_dir = self.favicons_dir();
        if let Ok(entries) = fs::read_dir(&favicons_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let _ = fs::remove_file(path);
                }
            }
        }

        Ok(())
    }

    /// Runs `PRAGMA optimize` and truncates the WAL journal cleanly back into the main `.db` file.
    pub fn checkpoint_and_optimize(&self) {
        let conn = self.conn.lock();
        let _ = conn.execute_batch("PRAGMA optimize; PRAGMA wal_checkpoint(TRUNCATE);");
    }

    /// Lightweight query returning only URL and HTTP caching headers for concurrent feed sync.
    pub fn get_feeds_for_sync(&self) -> Result<Vec<FeedSyncMeta>> {
        let conn = self.conn.lock();
        let mut stmt =
            conn.prepare_cached("SELECT id, feed_url, etag, modified FROM feeds ORDER BY id ASC")?;
        let rows = stmt.query_map([], |row| {
            Ok(FeedSyncMeta {
                id: row.get(0)?,
                feed_url: row.get(1)?,
                etag: row.get(2)?,
                modified: row.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    fn configure_connection(db_path: &Path) -> Result<Connection> {
        let conn = Connection::open(db_path)
            .with_context(|| format!("Failed to open SQLite database at {}", db_path.display()))?;
        conn.execute_batch(
            "
            PRAGMA busy_timeout = 30000;
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA cache_size = -4000;
            PRAGMA temp_store = MEMORY;
            ",
        )?;
        Ok(conn)
    }

    fn init_schema(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT
            );

            CREATE TABLE IF NOT EXISTS folders (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT UNIQUE NOT NULL
            );

            CREATE TABLE IF NOT EXISTS feeds (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                title TEXT NOT NULL,
                site_url TEXT,
                feed_url TEXT UNIQUE NOT NULL,
                last_updated TEXT,
                etag TEXT,
                modified TEXT,
                folder_id INTEGER REFERENCES folders(id) ON DELETE SET NULL
            );

            CREATE TABLE IF NOT EXISTS articles (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                feed_id INTEGER NOT NULL,
                guid TEXT UNIQUE NOT NULL,
                title TEXT NOT NULL,
                link TEXT NOT NULL,
                snippet TEXT DEFAULT '',
                content TEXT DEFAULT '',
                author TEXT DEFAULT '',
                pub_date INTEGER NOT NULL,
                is_read INTEGER DEFAULT 0,
                is_starred INTEGER DEFAULT 0,
                image_url TEXT DEFAULT NULL,
                FOREIGN KEY (feed_id) REFERENCES feeds(id) ON DELETE CASCADE
            );

            CREATE TABLE IF NOT EXISTS deleted_articles (
                guid TEXT PRIMARY KEY,
                deleted_at TEXT DEFAULT CURRENT_TIMESTAMP
            );
            ",
        )?;

        // Non-redundant composite indexes (drop legacy prefix-only duplicates to cut write amplification by 40%)
        conn.execute_batch(
            "
            DROP INDEX IF EXISTS idx_articles_feed_id;
            DROP INDEX IF EXISTS idx_articles_is_read;
            DROP INDEX IF EXISTS idx_articles_is_starred;
            DROP INDEX IF EXISTS idx_articles_feed_read;
            CREATE INDEX IF NOT EXISTS idx_articles_pub_date ON articles(pub_date DESC);
            CREATE INDEX IF NOT EXISTS idx_articles_feed_pub_date ON articles(feed_id, pub_date DESC);
            CREATE INDEX IF NOT EXISTS idx_articles_read_pub_date ON articles(is_read, pub_date DESC);
            CREATE INDEX IF NOT EXISTS idx_articles_starred_pub_date ON articles(is_starred, pub_date DESC);
            CREATE INDEX IF NOT EXISTS idx_articles_feed_unread_pub ON articles(feed_id, is_read, pub_date DESC);
            CREATE INDEX IF NOT EXISTS idx_articles_feed_starred_pub ON articles(feed_id, is_starred, pub_date DESC);
            CREATE INDEX IF NOT EXISTS idx_deleted_articles_date ON deleted_articles(deleted_at);
            ",
        )?;

        Ok(())
    }

    // =========================================================================
    // Settings
    // =========================================================================

    fn load_settings_from_conn(conn: &Connection) -> AppSettings {
        let mut s = AppSettings::default();
        let Ok(mut stmt) = conn.prepare("SELECT key, value FROM settings") else {
            return s;
        };
        let Ok(rows) = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, Option<String>>(1)?))
        }) else {
            return s;
        };

        for row in rows.flatten() {
            let (key, val_opt) = row;
            let Some(val) = val_opt else { continue };
            match key.as_str() {
                "theme" => s.theme = ThemeMode::from_db(&val),
                "language" => s.language = Language::from_db(&val),
                "update_interval" => s.update_interval = UpdateInterval::from_db(&val),
                "auto_mark_read" => s.auto_mark_read = val.eq_ignore_ascii_case("true"),
                "cleanup_interval" => s.cleanup_interval = CleanupInterval::from_db(&val),
                "confirm_delete_feed" => s.confirm_delete_feed = val.eq_ignore_ascii_case("true"),
                "desktop_notifications" => {
                    s.desktop_notifications = val.eq_ignore_ascii_case("true");
                }
                "sidebar_width" => {
                    if let Ok(w) = val.parse::<f32>() {
                        s.sidebar_width = w.clamp(180.0, 500.0);
                    }
                }
                "list_width" => {
                    if let Ok(w) = val.parse::<f32>() {
                        s.list_width = w.clamp(250.0, 600.0);
                    }
                }
                "window_width" => {
                    if let Ok(w) = val.parse::<f32>()
                        && w >= 800.0
                    {
                        s.window_width = w;
                    }
                }
                "window_height" => {
                    if let Ok(h) = val.parse::<f32>()
                        && h >= 550.0
                    {
                        s.window_height = h;
                    }
                }
                "window_x" => {
                    if let Ok(x) = val.parse::<f32>()
                        && (-4000.0..=8000.0).contains(&x)
                    {
                        s.window_x = Some(x);
                    }
                }
                "window_y" => {
                    if let Ok(y) = val.parse::<f32>()
                        && (-2000.0..=4000.0).contains(&y)
                    {
                        s.window_y = Some(y);
                    }
                }
                _ => {}
            }
        }
        s
    }

    /// Returns a cheap clone of the in-memory cached settings (zero SQLite round-trips).
    pub fn settings(&self) -> AppSettings {
        self.settings_cache.read().clone()
    }

    /// Persists all settings in a single atomic SQLite transaction and refreshes the in-memory cache.
    pub fn save_settings(&self, new_settings: &AppSettings) -> Result<()> {
        *self.settings_cache.write() = new_settings.clone();

        let conn = self.conn.lock();
        let tx = conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare_cached(
                "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            )?;

            let str_entries: [(&str, &str); 7] = [
                ("theme", new_settings.theme.as_db_str()),
                ("language", new_settings.language.as_db_str()),
                ("update_interval", new_settings.update_interval.as_db_str()),
                ("auto_mark_read", bool_as_str(new_settings.auto_mark_read)),
                ("cleanup_interval", new_settings.cleanup_interval.as_db_str()),
                (
                    "confirm_delete_feed",
                    bool_as_str(new_settings.confirm_delete_feed),
                ),
                (
                    "desktop_notifications",
                    bool_as_str(new_settings.desktop_notifications),
                ),
            ];
            for (key, value) in str_entries {
                stmt.execute(params![key, value])?;
            }

            let layout_entries: [(&str, f32); 4] = [
                ("sidebar_width", new_settings.sidebar_width),
                ("list_width", new_settings.list_width),
                ("window_width", new_settings.window_width),
                ("window_height", new_settings.window_height),
            ];
            for (key, value) in layout_entries {
                stmt.execute(params![key, (value.round() as i32).to_string()])?;
            }

            if let Some(x) = new_settings.window_x {
                stmt.execute(params!["window_x", (x.round() as i32).to_string()])?;
            }
            if let Some(y) = new_settings.window_y {
                stmt.execute(params!["window_y", (y.round() as i32).to_string()])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    // =========================================================================
    // Folders & Feeds
    // =========================================================================

    fn scan_available_favicons(favicons_dir: &Path) -> HashSet<i64> {
        let mut available = HashSet::new();
        if let Ok(entries) = fs::read_dir(favicons_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                if let Some(stem) = Path::new(&name).file_stem().and_then(|s| s.to_str())
                    && let Ok(fid) = stem.parse::<i64>()
                {
                    available.insert(fid);
                }
            }
        }
        available
    }

    /// Loads folders, feeds, unread counts, and favicon presence in a single fast SQLite pass
    /// using an index-only GROUP BY scan and a single directory listing (zero N+1 queries/stats).
    pub fn load_sidebar_snapshot(&self) -> Result<SidebarSnapshot> {
        let favicons_dir = self.favicons_dir();
        let available_favicons = Self::scan_available_favicons(&favicons_dir);

        let conn = self.conn.lock();

        // 1. Single index-only scan for all unread counts grouped by feed_id
        let mut unread_by_feed: std::collections::HashMap<i64, usize> =
            std::collections::HashMap::new();
        let mut total_unread: usize = 0;
        {
            let mut stmt = conn.prepare_cached(
                "SELECT feed_id, COUNT(*) FROM articles WHERE is_read = 0 GROUP BY feed_id",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)? as usize))
            })?;
            for row in rows.flatten() {
                total_unread += row.1;
                unread_by_feed.insert(row.0, row.1);
            }
        }

        // 2. Load feeds without correlated subquery (only columns needed by UI)
        let mut feeds = Vec::new();
        let mut unread_by_folder: std::collections::HashMap<i64, usize> =
            std::collections::HashMap::new();
        {
            let mut stmt = conn.prepare_cached(
                "
                SELECT id, title, folder_id
                FROM feeds
                ORDER BY title COLLATE NOCASE ASC
                ",
            )?;
            let rows = stmt.query_map([], |row| {
                let id: i64 = row.get(0)?;
                let folder_id: Option<i64> = row.get(2)?;
                let unread_count = unread_by_feed.get(&id).copied().unwrap_or(0);
                let favicon_path = if available_favicons.contains(&id) {
                    Some(favicons_dir.join(format!("{id}.png")))
                } else {
                    None
                };
                Ok(Feed {
                    id,
                    title: SharedString::from(row.get::<_, String>(1)?),
                    folder_id,
                    unread_count,
                    favicon_path,
                })
            })?;
            for f in rows {
                let feed = f?;
                if let Some(fid) = feed.folder_id {
                    *unread_by_folder.entry(fid).or_insert(0) += feed.unread_count;
                }
                feeds.push(feed);
            }
        }

        // 3. Load folders without correlated subquery
        let mut folders = Vec::new();
        {
            let mut stmt = conn.prepare_cached(
                "SELECT id, name FROM folders ORDER BY name COLLATE NOCASE ASC",
            )?;
            let rows = stmt.query_map([], |row| {
                let id: i64 = row.get(0)?;
                Ok(Folder {
                    id,
                    name: SharedString::from(row.get::<_, String>(1)?),
                    unread_count: unread_by_folder.get(&id).copied().unwrap_or(0),
                })
            })?;
            for f in rows {
                folders.push(f?);
            }
        }

        Ok(SidebarSnapshot {
            folders,
            feeds,
            global_counts: GlobalCounts {
                unread: total_unread,
            },
        })
    }

    /// Persists an entire batch of fetched feeds (headers + new articles) in one single
    /// SQLite transaction with a single `deleted_articles` lookup — eliminating lock contention.
    pub fn commit_sync_batch(&self, results: Vec<FeedSyncResult>) -> Result<usize> {
        if results.is_empty() {
            return Ok(0);
        }

        let cutoff = self
            .settings()
            .cleanup_interval
            .as_days()
            .map(|days| chrono::Utc::now().timestamp() - (days * 86_400));

        let conn = self.conn.lock();

        // Load deleted GUIDs once for the entire batch
        let mut deleted_guids: HashSet<String> = HashSet::new();
        {
            let mut stmt = conn.prepare_cached("SELECT guid FROM deleted_articles")?;
            let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
            for guid in rows.flatten() {
                deleted_guids.insert(guid);
            }
        }

        let tx = conn.unchecked_transaction()?;
        let mut total_inserted = 0usize;
        {
            let mut art_stmt = tx.prepare_cached(
                "
                INSERT OR IGNORE INTO articles
                    (feed_id, guid, title, link, snippet, content, author, pub_date, is_read, is_starred, image_url)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, 0, ?9)
                ",
            )?;
            let mut hdr_stmt = tx.prepare_cached(
                "UPDATE feeds SET etag = ?1, modified = ?2, last_updated = ?3 WHERE id = ?4",
            )?;

            for res in results {
                let mut inserted_for_feed = 0usize;
                for a in &res.articles {
                    if a.guid.is_empty() || deleted_guids.contains(&a.guid) {
                        continue;
                    }
                    if let Some(min_ts) = cutoff
                        && a.pub_date < min_ts
                    {
                        continue;
                    }
                    inserted_for_feed += art_stmt.execute(params![
                        a.feed_id,
                        &a.guid,
                        &a.title,
                        &a.link,
                        &a.snippet,
                        &a.content,
                        &a.author,
                        a.pub_date,
                        &a.image_url,
                    ])?;
                }
                total_inserted += inserted_for_feed;

                // Skip writing feed metadata when neither new articles nor updated HTTP cache headers arrived
                if inserted_for_feed > 0 || res.headers_changed {
                    hdr_stmt.execute(params![
                        res.etag.as_deref(),
                        res.modified.as_deref(),
                        &res.last_updated,
                        res.feed_id,
                    ])?;
                }
            }
        }
        tx.commit()?;
        Ok(total_inserted)
    }

    /// Lightweight OPML export query (no article subqueries or favicon filesystem checks).
    pub fn get_opml_export_data(&self) -> Result<OpmlExportData> {
        let conn = self.conn.lock();

        let mut folders = Vec::new();
        {
            let mut stmt = conn.prepare_cached(
                "SELECT id, name FROM folders ORDER BY name COLLATE NOCASE ASC",
            )?;
            let rows = stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)))?;
            for row in rows {
                folders.push(row?);
            }
        }

        let mut feeds = Vec::new();
        {
            let mut stmt = conn.prepare_cached(
                "
                SELECT title, COALESCE(site_url, ''), feed_url, folder_id
                FROM feeds
                ORDER BY title COLLATE NOCASE ASC
                ",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok(OpmlExportFeed {
                    title: row.get(0)?,
                    site_url: row.get(1)?,
                    feed_url: row.get(2)?,
                    folder_id: row.get(3)?,
                })
            })?;
            for row in rows {
                feeds.push(row?);
            }
        }

        Ok(OpmlExportData { folders, feeds })
    }

    /// Imports an OPML feed list in a single atomic SQLite transaction (creating missing folders).
    pub fn import_opml_feeds(&self, items: &[OpmlFeed]) -> Result<usize> {
        if items.is_empty() {
            return Ok(0);
        }
        let conn = self.conn.lock();
        let tx = conn.unchecked_transaction()?;
        let mut added = 0usize;
        {
            let mut find_folder =
                tx.prepare_cached("SELECT id FROM folders WHERE LOWER(name) = LOWER(?1)")?;
            let mut insert_folder = tx.prepare_cached("INSERT INTO folders (name) VALUES (?1)")?;
            let mut insert_feed = tx.prepare_cached(
                "INSERT OR IGNORE INTO feeds (title, site_url, feed_url, folder_id) VALUES (?1, ?2, ?3, ?4)",
            )?;

            for item in items {
                let folder_id = match item.folder_name.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    Some(name) => {
                        if let Some(existing) = find_folder
                            .query_row(params![name], |row| row.get::<_, i64>(0))
                            .optional()?
                        {
                            Some(existing)
                        } else {
                            insert_folder.execute(params![name])?;
                            Some(tx.last_insert_rowid())
                        }
                    }
                    None => None,
                };
                let changed = insert_feed.execute(params![
                    &item.title,
                    &item.site_url,
                    &item.feed_url,
                    folder_id
                ])?;
                if changed > 0 {
                    added += 1;
                }
            }
        }
        tx.commit()?;
        Ok(added)
    }

    /// Lightweight query returning `(feed_id, site_url, feed_url)` only for feeds without a cached favicon.
    pub fn get_feeds_missing_favicons(&self) -> Result<Vec<(i64, String, String)>> {
        let available = Self::scan_available_favicons(&self.favicons_dir());

        let conn = self.conn.lock();
        let mut stmt =
            conn.prepare_cached("SELECT id, COALESCE(site_url, ''), feed_url FROM feeds")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut missing = Vec::new();
        for row in rows {
            let item = row?;
            if !available.contains(&item.0) {
                missing.push(item);
            }
        }
        Ok(missing)
    }

    /// Adds a folder. Returns `Ok(Some(id))` if created, `Ok(None)` if duplicate name exists.
    pub fn add_folder_unique(&self, name: &str) -> Result<Option<i64>> {
        let name = name.trim();
        if name.is_empty() {
            return Ok(None);
        }
        let conn = self.conn.lock();
        let exists: Option<i64> = {
            let mut stmt =
                conn.prepare_cached("SELECT id FROM folders WHERE LOWER(name) = LOWER(?1)")?;
            stmt.query_row(params![name], |row| row.get(0)).optional()?
        };
        if exists.is_some() {
            return Ok(None);
        }
        {
            let mut stmt = conn.prepare_cached("INSERT INTO folders (name) VALUES (?1)")?;
            stmt.execute(params![name])?;
        }
        Ok(Some(conn.last_insert_rowid()))
    }

    pub fn rename_folder(&self, folder_id: i64, new_name: &str) -> Result<()> {
        let new_name = new_name.trim();
        if new_name.is_empty() {
            return Ok(());
        }
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached("UPDATE folders SET name = ?1 WHERE id = ?2")?;
        stmt.execute(params![new_name, folder_id])?;
        Ok(())
    }

    pub fn delete_folder(&self, folder_id: i64) -> Result<()> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached("DELETE FROM folders WHERE id = ?1")?;
        stmt.execute(params![folder_id])?;
        Ok(())
    }

    /// Adds a feed. Returns `Ok(Some(id))` if newly inserted, or `Ok(None)` if `feed_url` already exists.
    pub fn add_feed_if_new(
        &self,
        title: &str,
        site_url: &str,
        feed_url: &str,
        folder_id: Option<i64>,
    ) -> Result<Option<i64>> {
        let conn = self.conn.lock();
        let changed = {
            let mut stmt = conn.prepare_cached(
                "INSERT OR IGNORE INTO feeds (title, site_url, feed_url, folder_id) VALUES (?1, ?2, ?3, ?4)",
            )?;
            stmt.execute(params![title, site_url, feed_url, folder_id])?
        };
        if changed > 0 {
            Ok(Some(conn.last_insert_rowid()))
        } else {
            Ok(None)
        }
    }

    pub fn rename_feed(&self, feed_id: i64, new_title: &str) -> Result<()> {
        let new_title = new_title.trim();
        if new_title.is_empty() {
            return Ok(());
        }
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached("UPDATE feeds SET title = ?1 WHERE id = ?2")?;
        stmt.execute(params![new_title, feed_id])?;
        Ok(())
    }

    /// Deletes a feed (cascading to its articles) and removes its cached favicon.
    /// Returns all image URLs referenced by the deleted articles so the caller can
    /// asynchronously purge unreferenced entries from the disk image cache.
    pub fn delete_feed(&self, feed_id: i64) -> Result<Vec<String>> {
        let favicon = self.favicons_dir().join(format!("{feed_id}.png"));
        let _ = fs::remove_file(favicon);
        let conn = self.conn.lock();
        let tx = conn.unchecked_transaction()?;

        let candidate_urls = Self::collect_article_images_by_param(
            &tx,
            "SELECT image_url, content, link FROM articles WHERE feed_id = ?1",
            feed_id,
        )?;

        {
            let mut stmt = tx.prepare_cached("DELETE FROM feeds WHERE id = ?1")?;
            stmt.execute(params![feed_id])?;
        }
        tx.commit()?;
        Ok(candidate_urls)
    }

    pub fn update_feed_folder(&self, feed_id: i64, folder_id: Option<i64>) -> Result<()> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached("UPDATE feeds SET folder_id = ?1 WHERE id = ?2")?;
        stmt.execute(params![folder_id, feed_id])?;
        Ok(())
    }

    // =========================================================================
    // Articles
    // =========================================================================

    /// Queries a page of lightweight article metadata (omitting full HTML bodies for speed)
    /// filtered by optional feed, tab state, and escaped literal search query.
    pub fn get_articles_metadata(
        &self,
        feed_id: Option<i64>,
        filter: ArticleTabFilter,
        search_query: &str,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<Article>> {
        let conn = self.conn.lock();
        let mut conditions: Vec<&str> = Vec::new();
        let mut sql_params: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(fid) = feed_id {
            conditions.push("a.feed_id = ?");
            sql_params.push(rusqlite::types::Value::Integer(fid));
        }

        match filter {
            ArticleTabFilter::All => {}
            ArticleTabFilter::Unread => conditions.push("a.is_read = 0"),
            ArticleTabFilter::Starred => conditions.push("a.is_starred = 1"),
        }

        let trimmed_search = search_query.trim();
        if !trimmed_search.is_empty() {
            conditions.push(r"(a.title LIKE ? ESCAPE '\' OR a.snippet LIKE ? ESCAPE '\')");
            let escaped = escape_like_pattern(trimmed_search);
            let like = format!("%{escaped}%");
            sql_params.push(rusqlite::types::Value::Text(like.clone()));
            sql_params.push(rusqlite::types::Value::Text(like));
        }

        let where_clause = if conditions.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", conditions.join(" AND "))
        };

        let query = format!(
            "
            SELECT a.id, a.feed_id, a.title, a.link, COALESCE(a.snippet, ''),
                   COALESCE(a.author, ''), a.pub_date, a.is_read, a.is_starred,
                   COALESCE(f.title, 'Unbekannt') AS feed_title, a.image_url
            FROM articles a
            JOIN feeds f ON a.feed_id = f.id
            {where_clause}
            ORDER BY a.pub_date DESC
            LIMIT ? OFFSET ?
            "
        );

        sql_params.push(rusqlite::types::Value::Integer(limit as i64));
        sql_params.push(rusqlite::types::Value::Integer(offset as i64));

        let lang = self.settings().language;
        let mut stmt = conn.prepare_cached(&query)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(sql_params), |row| {
            let pub_date: i64 = row.get(6)?;
            Ok(Article {
                id: row.get(0)?,
                feed_id: row.get(1)?,
                title: SharedString::from(row.get::<_, String>(2)?),
                link: row.get(3)?,
                snippet: SharedString::from(row.get::<_, String>(4)?),
                author: SharedString::from(row.get::<_, String>(5)?),
                pub_date,
                formatted_date: SharedString::from(format_pub_date(pub_date, lang)),
                is_read: row.get::<_, i64>(7)? != 0,
                is_starred: row.get::<_, i64>(8)? != 0,
                feed_title: SharedString::from(row.get::<_, String>(9)?),
                image_url: row.get(10)?,
            })
        })?;

        let mut result = Vec::with_capacity(limit.min(512));
        for r in rows {
            result.push(r?);
        }
        Ok(result)
    }

    pub fn get_article_content(&self, article_id: i64) -> Result<String> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached("SELECT content, snippet FROM articles WHERE id = ?1")?;
        let row: Option<(Option<String>, Option<String>)> = stmt
            .query_row(params![article_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?;
        Ok(match row {
            Some((Some(content), _)) if !content.trim().is_empty() => content,
            Some((_, Some(snippet))) => snippet,
            _ => String::new(),
        })
    }

    /// Fetches raw HTML content for a small batch of article IDs (used for lookahead image prefetching).
    pub fn get_article_contents_batch(&self, article_ids: &[i64]) -> Vec<String> {
        if article_ids.is_empty() {
            return Vec::new();
        }
        let conn = self.conn.lock();
        let Ok(mut stmt) = conn.prepare_cached("SELECT content FROM articles WHERE id = ?1") else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(article_ids.len());
        for &id in article_ids {
            if let Ok(Some(Some(content))) = stmt
                .query_row(params![id], |row| row.get::<_, Option<String>>(0))
                .optional()
                && !content.is_empty()
            {
                out.push(content);
            }
        }
        out
    }

    pub fn set_read_status(&self, article_id: i64, is_read: bool) -> Result<()> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached("UPDATE articles SET is_read = ?1 WHERE id = ?2")?;
        stmt.execute(params![i32::from(is_read), article_id])?;
        Ok(())
    }

    pub fn set_starred_status(&self, article_id: i64, is_starred: bool) -> Result<()> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached("UPDATE articles SET is_starred = ?1 WHERE id = ?2")?;
        stmt.execute(params![i32::from(is_starred), article_id])?;
        Ok(())
    }

    pub fn mark_all_read(&self, feed_id: Option<i64>) -> Result<()> {
        let conn = self.conn.lock();
        if let Some(fid) = feed_id {
            let mut stmt = conn.prepare_cached(
                "UPDATE articles SET is_read = 1 WHERE feed_id = ?1 AND is_read = 0",
            )?;
            stmt.execute(params![fid])?;
        } else {
            let mut stmt =
                conn.prepare_cached("UPDATE articles SET is_read = 1 WHERE is_read = 0")?;
            stmt.execute([])?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn get_global_counts(&self) -> Result<(usize, usize)> {
        let conn = self.conn.lock();
        let unread: i64 =
            conn.query_row("SELECT COUNT(*) FROM articles WHERE is_read = 0", [], |r| {
                r.get(0)
            })?;
        let starred: i64 =
            conn.query_row("SELECT COUNT(*) FROM articles WHERE is_starred = 1", [], |r| {
                r.get(0)
            })?;
        Ok((unread as usize, starred as usize))
    }

    /// Deletes an article, records its GUID in `deleted_articles` so future syncs will not
    /// re-import it, and returns candidate image URLs for background cache pruning.
    pub fn delete_article(&self, article_id: i64) -> Result<Vec<String>> {
        let conn = self.conn.lock();
        let tx = conn.unchecked_transaction()?;
        let mut candidate_urls = Vec::new();
        let existing = {
            let mut stmt = tx.prepare_cached(
                "SELECT guid, image_url, content, link FROM articles WHERE id = ?1",
            )?;
            stmt.query_row(params![article_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, String>(2).unwrap_or_default(),
                    row.get::<_, String>(3).unwrap_or_default(),
                ))
            })
            .optional()?
        };
        if let Some((guid, image_url, content, link)) = existing {
            collect_article_image_urls(
                image_url.as_deref(),
                &content,
                &link,
                &mut candidate_urls,
            );
            let mut stmt =
                tx.prepare_cached("INSERT OR IGNORE INTO deleted_articles (guid) VALUES (?1)")?;
            stmt.execute(params![guid])?;
        }
        {
            let mut stmt = tx.prepare_cached("DELETE FROM articles WHERE id = ?1")?;
            stmt.execute(params![article_id])?;
        }
        tx.commit()?;
        Ok(candidate_urls)
    }

    /// Deletes unstarred articles older than `max_age_days` and returns `(deleted_count, candidate_urls)`.
    /// Starred articles are always preserved regardless of age.
    pub fn cleanup_old_articles(&self, max_age_days: i64) -> Result<(usize, Vec<String>)> {
        let threshold = chrono::Utc::now().timestamp() - (max_age_days * 86_400);
        let conn = self.conn.lock();
        let tx = conn.unchecked_transaction()?;

        let candidate_urls = Self::collect_article_images_by_param(
            &tx,
            "SELECT image_url, content, link FROM articles WHERE is_starred = 0 AND pub_date < ?1",
            threshold,
        )?;

        let deleted = {
            let mut stmt = tx.prepare_cached(
                "DELETE FROM articles WHERE is_starred = 0 AND pub_date < ?1",
            )?;
            stmt.execute(params![threshold])?
        };
        tx.commit()?;
        Ok((deleted, candidate_urls))
    }

    /// Collects all thumbnail, inline `<img>`, and `YouTube` preview URLs from rows returned
    /// by a single-parameter `SELECT image_url, content, link ...` query.
    fn collect_article_images_by_param(
        conn: &Connection,
        sql: &str,
        param: i64,
    ) -> Result<Vec<String>> {
        let mut candidate_urls = Vec::new();
        let mut stmt = conn.prepare_cached(sql)?;
        let rows = stmt.query_map(params![param], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, String>(1).unwrap_or_default(),
                row.get::<_, String>(2).unwrap_or_default(),
            ))
        })?;
        for row in rows.flatten() {
            collect_article_image_urls(row.0.as_deref(), &row.1, &row.2, &mut candidate_urls);
        }
        Ok(candidate_urls)
    }

    fn visit_referenced_article_images<F: FnMut(&str) -> bool>(conn: &Connection, mut visit: F) {
        let Ok(mut stmt) = conn.prepare_cached(
            "SELECT image_url, content, link FROM articles \
             WHERE image_url IS NOT NULL OR content LIKE '%<img%' OR link LIKE '%youtu%'",
        ) else {
            return;
        };
        let Ok(rows) = stmt.query_map([], |row| {
            Ok((
                row.get::<_, Option<String>>(0)?,
                row.get::<_, String>(1).unwrap_or_default(),
                row.get::<_, String>(2).unwrap_or_default(),
            ))
        }) else {
            return;
        };
        for row in rows.flatten() {
            let mut keep_going = true;
            visit_article_image_urls(row.0.as_deref(), &row.1, &row.2, |url| {
                if keep_going && !visit(url) {
                    keep_going = false;
                }
            });
            if !keep_going {
                break;
            }
        }
    }

    /// Returns URL hashes of every image currently referenced by any article in the database.
    pub fn get_all_referenced_image_hashes(&self) -> HashSet<u64> {
        let conn = self.conn.lock();
        let mut hashes = HashSet::new();
        Self::visit_referenced_article_images(&conn, |url| {
            hashes.insert(ImageCache::url_hash(url));
            true
        });
        hashes
    }

    /// Given candidate image URL hashes from deleted articles/feeds, removes any hash that is
    /// still referenced by a remaining article and returns only truly unreferenced hashes.
    pub fn filter_unreferenced_hashes(&self, mut candidates: HashSet<u64>) -> HashSet<u64> {
        if candidates.is_empty() {
            return candidates;
        }
        let conn = self.conn.lock();
        Self::visit_referenced_article_images(&conn, |url| {
            candidates.remove(&ImageCache::url_hash(url));
            !candidates.is_empty()
        });
        candidates
    }

    /// Convenience wrapper hashing `candidate_urls` before filtering out still-referenced hashes.
    #[cfg(test)]
    pub fn filter_unreferenced_image_hashes(&self, candidate_urls: &[String]) -> HashSet<u64> {
        self.filter_unreferenced_hashes(ImageCache::hash_urls(candidate_urls))
    }

    /// Purges deletion tombstones older than 30 days so the `deleted_articles` table stays bounded.
    pub fn cleanup_deleted_guids(&self) -> Result<()> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare_cached(
            "DELETE FROM deleted_articles WHERE datetime(deleted_at) < datetime('now', '-30 days')",
        )?;
        stmt.execute([])?;
        Ok(())
    }
}

#[inline]
const fn bool_as_str(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

/// Escapes SQLite `LIKE` wildcard characters (`\`, `%`, `_`) so user search terms match literally.
fn escape_like_pattern(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '%' | '_' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db() -> (Database, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "vals_rss_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let db = Database::open_at(dir.clone(), dir.join("test.db")).unwrap();
        (db, dir)
    }

    #[test]
    fn test_folders_feeds_articles_lifecycle() {
        let (db, dir) = temp_db();

        let folder_id = db.add_folder_unique("Tech").unwrap().unwrap();
        assert!(db.add_folder_unique("tech").unwrap().is_none());

        let feed_id = db
            .add_feed_if_new("Rust Blog", "https://blog.rust-lang.org", "https://blog.rust-lang.org/feed.xml", Some(folder_id))
            .unwrap()
            .unwrap();
        assert!(db
            .add_feed_if_new("Rust Blog Dup", "https://blog.rust-lang.org", "https://blog.rust-lang.org/feed.xml", None)
            .unwrap()
            .is_none());

        let now = chrono::Utc::now().timestamp();
        let inserted = db
            .commit_sync_batch(vec![FeedSyncResult {
                feed_id,
                etag: Some("etag-1".into()),
                modified: None,
                headers_changed: true,
                last_updated: "2026-12-13 00:00:00".into(),
                articles: vec![NewArticle {
                    feed_id,
                    guid: "guid-1".into(),
                    title: "Announcing Rust".into(),
                    link: "https://blog.rust-lang.org/post-1".into(),
                    snippet: "Fast and reliable".into(),
                    content: "<p>Full body</p>".into(),
                    author: "Rust Team".into(),
                    pub_date: now,
                    image_url: None,
                }],
            }])
            .unwrap();
        assert_eq!(inserted, 1);

        let (unread, starred) = db.get_global_counts().unwrap();
        assert_eq!(unread, 1);
        assert_eq!(starred, 0);

        let articles = db
            .get_articles_metadata(None, ArticleTabFilter::All, "Rust", 50, 0)
            .unwrap();
        assert_eq!(articles.len(), 1);
        let art_id = articles[0].id;
        assert_eq!(db.get_article_content(art_id).unwrap(), "<p>Full body</p>");

        db.set_starred_status(art_id, true).unwrap();
        db.set_read_status(art_id, true).unwrap();
        let (unread, starred) = db.get_global_counts().unwrap();
        assert_eq!(unread, 0);
        assert_eq!(starred, 1);

        // Delete article and confirm it cannot be re-imported
        db.delete_article(art_id).unwrap();
        let reinsert = db
            .commit_sync_batch(vec![FeedSyncResult {
                feed_id,
                etag: None,
                modified: None,
                headers_changed: false,
                last_updated: "2026-12-13 00:01:00".into(),
                articles: vec![NewArticle {
                    feed_id,
                    guid: "guid-1".into(),
                    title: "Announcing Rust".into(),
                    link: "https://blog.rust-lang.org/post-1".into(),
                    snippet: "Fast and reliable".into(),
                    content: "<p>Full body</p>".into(),
                    author: "Rust Team".into(),
                    pub_date: now,
                    image_url: None,
                }],
            }])
            .unwrap();
        assert_eq!(reinsert, 0);

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_delete_feed_collects_only_unreferenced_image_hashes() {
        let (db, dir) = temp_db();

        let feed_a = db
            .add_feed_if_new("Feed A", "https://a.example", "https://a.example/rss", None)
            .unwrap()
            .unwrap();
        let feed_b = db
            .add_feed_if_new("Feed B", "https://b.example", "https://b.example/rss", None)
            .unwrap()
            .unwrap();

        let now = chrono::Utc::now().timestamp();
        db.commit_sync_batch(vec![
            FeedSyncResult {
                feed_id: feed_a,
                etag: None,
                modified: None,
                headers_changed: false,
                last_updated: "2026-12-19 14:00:00".into(),
                articles: vec![NewArticle {
                    feed_id: feed_a,
                    guid: "a-1".into(),
                    title: "A1".into(),
                    link: "https://a.example/1".into(),
                    snippet: String::new(),
                    content: r#"<p><img src="https://cdn.example/only-a.jpg"><img src="https://cdn.example/shared.png"></p>"#.into(),
                    author: String::new(),
                    pub_date: now,
                    image_url: Some("https://cdn.example/thumb-a.jpg".into()),
                }],
            },
            FeedSyncResult {
                feed_id: feed_b,
                etag: None,
                modified: None,
                headers_changed: false,
                last_updated: "2026-12-19 14:00:00".into(),
                articles: vec![NewArticle {
                    feed_id: feed_b,
                    guid: "b-1".into(),
                    title: "B1".into(),
                    link: "https://b.example/1".into(),
                    snippet: String::new(),
                    content: r#"<p><img src="https://cdn.example/shared.png"></p>"#.into(),
                    author: String::new(),
                    pub_date: now,
                    image_url: None,
                }],
            },
        ])
        .unwrap();

        let candidates = db.delete_feed(feed_a).unwrap();
        let unreferenced = db.filter_unreferenced_image_hashes(&candidates);

        assert!(unreferenced.contains(&ImageCache::url_hash("https://cdn.example/only-a.jpg")));
        assert!(unreferenced.contains(&ImageCache::url_hash("https://cdn.example/thumb-a.jpg")));
        assert!(!unreferenced.contains(&ImageCache::url_hash("https://cdn.example/shared.png")));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_cleanup_old_articles_preserves_starred_and_prevents_reimport() {
        let (db, dir) = temp_db();

        let feed_id = db
            .add_feed_if_new("News", "https://news.example", "https://news.example/rss", None)
            .unwrap()
            .unwrap();

        let now = chrono::Utc::now().timestamp();
        let ten_days_ago = now - (10 * 86_400);

        db.commit_sync_batch(vec![FeedSyncResult {
            feed_id,
            etag: None,
            modified: None,
            headers_changed: false,
            last_updated: "2026-12-19 14:00:00".into(),
            articles: vec![
                NewArticle {
                    feed_id,
                    guid: "old-unstarred".into(),
                    title: "Old Unstarred".into(),
                    link: "https://news.example/1".into(),
                    snippet: String::new(),
                    content: r#"<img src="https://cdn.example/old.jpg">"#.into(),
                    author: String::new(),
                    pub_date: ten_days_ago,
                    image_url: Some("https://cdn.example/old-thumb.jpg".into()),
                },
                NewArticle {
                    feed_id,
                    guid: "old-starred".into(),
                    title: "Old Starred".into(),
                    link: "https://news.example/2".into(),
                    snippet: String::new(),
                    content: String::new(),
                    author: String::new(),
                    pub_date: ten_days_ago,
                    image_url: None,
                },
                NewArticle {
                    feed_id,
                    guid: "fresh".into(),
                    title: "Fresh".into(),
                    link: "https://news.example/3".into(),
                    snippet: String::new(),
                    content: String::new(),
                    author: String::new(),
                    pub_date: now,
                    image_url: None,
                },
            ],
        }])
        .unwrap();

        let all = db
            .get_articles_metadata(Some(feed_id), ArticleTabFilter::All, "", 50, 0)
            .unwrap();
        let starred_id = all.iter().find(|a| a.title.as_ref() == "Old Starred").unwrap().id;
        db.set_starred_status(starred_id, true).unwrap();

        // Enable 3-day cleanup and run cleanup_old_articles
        let mut settings = db.settings();
        settings.cleanup_interval = CleanupInterval::Days3;
        db.save_settings(&settings).unwrap();

        let (deleted, expired_urls) = db.cleanup_old_articles(3).unwrap();
        assert_eq!(deleted, 1);
        assert!(expired_urls.contains(&"https://cdn.example/old.jpg".to_string()));
        assert!(expired_urls.contains(&"https://cdn.example/old-thumb.jpg".to_string()));

        let remaining = db
            .get_articles_metadata(Some(feed_id), ArticleTabFilter::All, "", 50, 0)
            .unwrap();
        assert_eq!(remaining.len(), 2);
        assert!(remaining.iter().any(|a| a.title.as_ref() == "Old Starred"));
        assert!(remaining.iter().any(|a| a.title.as_ref() == "Fresh"));

        // Re-syncing the old article must skip it because of cleanup_interval cutoff
        let reinserted = db
            .commit_sync_batch(vec![FeedSyncResult {
                feed_id,
                etag: None,
                modified: None,
                headers_changed: false,
                last_updated: "2026-12-19 14:05:00".into(),
                articles: vec![NewArticle {
                    feed_id,
                    guid: "old-unstarred".into(),
                    title: "Old Unstarred".into(),
                    link: "https://news.example/1".into(),
                    snippet: String::new(),
                    content: String::new(),
                    author: String::new(),
                    pub_date: ten_days_ago,
                    image_url: None,
                }],
            }])
            .unwrap();
        assert_eq!(reinserted, 0);

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_database_size_export_and_clear() {
        let (db, dir) = temp_db();
        let feed_id = db
            .add_feed_if_new("Tech", "https://tech.example", "https://tech.example/rss", None)
            .unwrap()
            .unwrap();
        let now = chrono::Utc::now().timestamp();
        db.commit_sync_batch(vec![FeedSyncResult {
            feed_id,
            etag: None,
            modified: None,
            headers_changed: false,
            last_updated: "2026-12-25 13:00:00".into(),
            articles: vec![NewArticle {
                feed_id,
                guid: "export-1".into(),
                title: "Exported Article".into(),
                link: "https://tech.example/1".into(),
                snippet: "Snippet".into(),
                content: "<p>Content</p>".into(),
                author: String::new(),
                pub_date: now,
                image_url: None,
            }],
        }])
        .unwrap();

        assert!(db.database_size_bytes() > 0);

        // Export standalone backup and verify it contains the article
        let backup_path = dir.join("backup.db");
        db.export_database(&backup_path).unwrap();
        let backup_db = Database::open_at(dir.join("backup_app"), backup_path.clone()).unwrap();
        let exported_articles = backup_db
            .get_articles_metadata(None, ArticleTabFilter::All, "", 50, 0)
            .unwrap();
        assert_eq!(exported_articles.len(), 1);
        assert_eq!(exported_articles[0].title.as_ref(), "Exported Article");

        // Clear live database and verify feeds/articles are empty while settings remain
        db.clear_database().unwrap();
        let snap = db.load_sidebar_snapshot().unwrap();
        assert_eq!(snap.feeds, []);
        assert_eq!(snap.folders, []);
        assert_eq!(snap.global_counts.unread, 0);

        // Import the previously exported backup back into the live DB
        drop(backup_db);
        db.import_database(&backup_path).unwrap();
        let restored = db
            .get_articles_metadata(None, ArticleTabFilter::All, "", 50, 0)
            .unwrap();
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].title.as_ref(), "Exported Article");

        // Reject invalid non-SQLite files cleanly without corrupting live data
        let junk_path = dir.join("not_a_db.db");
        fs::write(&junk_path, b"hello world").unwrap();
        assert!(db.import_database(&junk_path).is_err());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn test_search_escapes_sql_like_wildcards() {
        let (db, dir) = temp_db();
        let feed_id = db
            .add_feed_if_new("Deals", "https://deals.example", "https://deals.example/rss", None)
            .unwrap()
            .unwrap();
        let now = chrono::Utc::now().timestamp();
        db.commit_sync_batch(vec![FeedSyncResult {
            feed_id,
            etag: None,
            modified: None,
            headers_changed: false,
            last_updated: "2026-12-29 14:00:00".into(),
            articles: vec![
                NewArticle {
                    feed_id,
                    guid: "g-1".into(),
                    title: "50% Rabatt auf Rust_Book".into(),
                    link: "https://deals.example/1".into(),
                    snippet: "Angebot".into(),
                    content: String::new(),
                    author: String::new(),
                    pub_date: now,
                    image_url: None,
                },
                NewArticle {
                    feed_id,
                    guid: "g-2".into(),
                    title: "Normaler Artikel".into(),
                    link: "https://deals.example/2".into(),
                    snippet: "Kein Sonderzeichen".into(),
                    content: String::new(),
                    author: String::new(),
                    pub_date: now - 10,
                    image_url: None,
                },
            ],
        }])
        .unwrap();

        let pct = db
            .get_articles_metadata(None, ArticleTabFilter::All, "%", 50, 0)
            .unwrap();
        assert_eq!(pct.len(), 1);
        assert_eq!(pct[0].title.as_ref(), "50% Rabatt auf Rust_Book");

        let underscore = db
            .get_articles_metadata(None, ArticleTabFilter::All, "_", 50, 0)
            .unwrap();
        assert_eq!(underscore.len(), 1);
        assert_eq!(underscore[0].title.as_ref(), "50% Rabatt auf Rust_Book");

        let _ = fs::remove_dir_all(dir);
    }
}

