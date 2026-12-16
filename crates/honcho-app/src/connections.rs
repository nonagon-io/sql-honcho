use std::rc::Rc;
use std::sync::Arc;

use gpui::{Action, App, Global, Hsla, Task};
use honcho_config::{
    Bundled, Cached, ColorTag, ConnectionStore, Keyring, SavedConnection, Secrets, WorkspaceStore,
};
use honcho_db::{ConnectConfig, DbError, DbRuntime, Driver, DriverKind, Session, SessionOptions};

use crate::theme::c;

/// Saved connections and what's needed to open them.
pub struct Connections {
    pub store: ConnectionStore,
    pub secrets: Arc<dyn Secrets>,
    pub runtime: Arc<DbRuntime>,
    /// Why the saved file couldn't be read. Saving is refused while set,
    /// so the file isn't replaced by an empty list.
    pub load_error: Option<String>,
    pub workspaces: WorkspaceStore,
    /// Why workspaces.json couldn't be read; it isn't saved over while set.
    pub workspaces_error: Option<String>,
}

impl Global for Connections {}

impl Connections {
    pub fn init(cx: &mut App) {
        let path = ConnectionStore::default_path()
            .unwrap_or_else(|| std::path::PathBuf::from("connections.json"));
        let (store, load_error) = match ConnectionStore::load(&path) {
            Ok(store) => (store, None),
            Err(e) => (ConnectionStore::empty(&path), Some(e.to_string())),
        };
        let path = path.with_file_name("workspaces.json");
        let (workspaces, workspaces_error) = match WorkspaceStore::load(&path) {
            Ok(w) => (w, None),
            Err(e) => (WorkspaceStore::empty(&path), Some(e.to_string())),
        };
        let runtime = DbRuntime::new().expect("couldn't start the database runtime");
        cx.set_global(Connections {
            store,
            secrets: platform_secrets(),
            runtime: Arc::new(runtime),
            load_error,
            workspaces,
            workspaces_error,
        });
    }

    /// The saved connections in the active workspace, in saved order.
    pub fn visible(&self) -> Vec<SavedConnection> {
        self.store
            .connections()
            .iter()
            .filter(|c| self.workspaces.shows(&c.id))
            .cloned()
            .collect()
    }

    pub fn save_workspaces(&self) -> Result<(), String> {
        if let Some(e) = &self.workspaces_error {
            return Err(format!(
                "Not saving over {}, which couldn't be read: {e}",
                self.workspaces.path().display()
            ));
        }
        self.workspaces.save().map_err(|e| e.to_string())
    }
}

/// What a connection's caches were made from; a change means they're of
/// some other server or database.
pub fn server_of(saved: &SavedConnection) -> String {
    serde_json::json!([
        saved.driver,
        saved.host,
        saved.port,
        saved.user,
        saved.database,
        saved.ssh
    ])
    .to_string()
}

/// Where a kind of per-connection cache goes, next to connections.json.
pub fn cache_dir(kind: &str, cx: &App) -> std::path::PathBuf {
    cx.global::<Connections>().store.path().with_file_name(kind)
}

/// Deletes the caches of connections that aren't saved any more.
pub fn forget_caches(saved: &std::collections::HashSet<String>, cx: &App) {
    for kind in ["browser-cache", "completion-cache"] {
        let Ok(files) = std::fs::read_dir(cache_dir(kind, cx)) else {
            continue;
        };
        for f in files.flatten() {
            let name = f.file_name().to_string_lossy().to_string();
            if name
                .strip_suffix(".json")
                .is_some_and(|id| !saved.contains(id))
            {
                let _ = std::fs::remove_file(f.path());
            }
        }
    }
}

/// On macOS each Keychain item asks separately, so every secret goes in
/// one. Elsewhere one entry per secret is fine, and Windows caps an entry
/// at 2.5KB.
fn platform_secrets() -> Arc<dyn Secrets> {
    if cfg!(target_os = "macos") {
        Arc::new(Bundled::new(Keyring))
    } else {
        Arc::new(Cached::new(Keyring))
    }
}

/// Makes the action a menu entry dispatches.
pub type MakeAction = fn() -> Box<dyn Action>;

/// Connections a plugin brings, which open through the plugin rather than
/// a driver. They're listed in their own group under Connect…, and a tab
/// on one reconnects at launch like any other.
pub trait ConnectionSource: 'static {
    /// What its connections are, "From Teammates" say.
    fn title(&self) -> &str;

    /// The heading a connection is listed under, when they aren't all one
    /// group: one per teammate, say.
    fn group(&self, _saved: &SavedConnection, _cx: &App) -> String {
        self.title().to_string()
    }

    /// Each needs an id no saved connection has; `driver` sets the dialect.
    fn connections(&self, cx: &App) -> Vec<SavedConnection>;

    fn open(
        &self,
        saved: &SavedConnection,
        database: Option<String>,
        cx: &App,
    ) -> Task<Result<Session, DbError>>;

    /// An entry at the bottom of the Connect… list for getting more, with
    /// what it does.
    fn more(&self) -> Option<(&'static str, MakeAction)> {
        None
    }
}

#[derive(Default)]
struct Sources(Vec<Rc<dyn ConnectionSource>>);

impl Global for Sources {}

pub fn add_source(source: impl ConnectionSource, cx: &mut App) {
    cx.default_global::<Sources>().0.push(Rc::new(source));
}

pub fn sources(cx: &App) -> Vec<Rc<dyn ConnectionSource>> {
    cx.try_global::<Sources>()
        .map(|s| s.0.clone())
        .unwrap_or_default()
}

fn source_of(id: &str, cx: &App) -> Option<(Rc<dyn ConnectionSource>, SavedConnection)> {
    sources(cx).into_iter().find_map(|source| {
        let saved = source.connections(cx).into_iter().find(|c| c.id == id)?;
        Some((source, saved))
    })
}

/// A connection made or picked inside a workspace belongs to it.
pub fn join_workspace(id: &str, cx: &mut App) -> Result<(), String> {
    let state = cx.global_mut::<Connections>();
    if state.workspaces.shows(id) {
        return Ok(());
    }
    state.workspaces.add_to_active(id);
    state.save_workspaces()
}

/// Adds `ids` to the workspaces that already have one of their kin.
pub fn join_alongside(
    ids: &[String],
    kin: impl Fn(&str) -> bool,
    cx: &mut App,
) -> Result<(), String> {
    let state = cx.global_mut::<Connections>();
    if !state.workspaces.join_alongside(ids, kin) {
        return Ok(());
    }
    state.save_workspaces()
}

/// Every plugin's connections, each with its group's title.
pub fn from_sources(cx: &App) -> Vec<(String, SavedConnection)> {
    sources(cx)
        .iter()
        .flat_map(|s| {
            s.connections(cx)
                .into_iter()
                .map(|c| (s.group(&c, cx), c))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// A saved connection, or one a plugin has, by id.
pub fn find(id: &str, cx: &App) -> Option<SavedConnection> {
    cx.global::<Connections>()
        .store
        .get(id)
        .cloned()
        .or_else(|| source_of(id, cx).map(|(_, saved)| saved))
}

/// Opens a session for a saved connection, on `database` if given. The
/// keyring read happens off the UI thread, since it can wait on a prompt.
pub fn open_session(
    saved: SavedConnection,
    database: Option<String>,
    cx: &App,
) -> Task<Result<Session, DbError>> {
    open(saved, database, false, cx)
}

/// Opens a separate read-only session for a saved connection, whether or
/// not the connection itself is read-only. Writes are refused before they
/// run, and the server is told the session is read-only where it can be.
pub fn open_read_only_session(saved: SavedConnection, cx: &App) -> Task<Result<Session, DbError>> {
    open(saved, None, true, cx)
}

fn open(
    saved: SavedConnection,
    database: Option<String>,
    force_read_only: bool,
    cx: &App,
) -> Task<Result<Session, DbError>> {
    if cx.global::<Connections>().store.get(&saved.id).is_none() {
        if let Some((source, saved)) = source_of(&saved.id, cx) {
            return source.open(&saved, database, cx);
        }
    }
    let Some(driver) = driver(saved.driver) else {
        return Task::ready(Err(DbError::Unsupported("this driver")));
    };
    let state = cx.global::<Connections>();
    let (secrets, runtime) = (state.secrets.clone(), state.runtime.clone());
    cx.background_executor().spawn(async move {
        let config = saved
            .connect_config(secrets.as_ref())
            .map_err(|e| DbError::Other(e.to_string()))?;
        let config = ConnectConfig {
            database: database.or(config.database.clone()),
            read_only: config.read_only || force_read_only,
            ..config
        };
        runtime
            .connect(driver, config, SessionOptions::default())
            .await
    })
}

/// A tab's open connection.
#[derive(Clone)]
pub struct ActiveConnection {
    pub saved: SavedConnection,
    pub session: Session,
}

pub fn driver(kind: DriverKind) -> Option<Arc<dyn Driver>> {
    match kind {
        DriverKind::MySql => Some(Arc::new(honcho_db::mysql::MySqlDriver)),
        DriverKind::SqlServer => Some(Arc::new(honcho_db::sqlserver::SqlServerDriver)),
        DriverKind::Postgres => Some(Arc::new(honcho_db::postgres::PostgresDriver)),
        DriverKind::Sqlite => Some(Arc::new(honcho_db::sqlite::SqliteDriver)),
        #[cfg(test)]
        DriverKind::Fake => Some(Arc::new(honcho_db::fake::FakeDriver::default())),
        #[cfg(not(test))]
        DriverKind::Fake => None,
    }
}

pub fn driver_name(kind: DriverKind) -> &'static str {
    match kind {
        DriverKind::MySql => "MySQL / MariaDB",
        DriverKind::SqlServer => "SQL Server",
        DriverKind::Postgres => "PostgreSQL",
        DriverKind::Sqlite => "SQLite",
        DriverKind::Fake => "Fake",
    }
}

pub fn default_port(kind: DriverKind) -> Option<u16> {
    match kind {
        DriverKind::MySql => Some(3306),
        DriverKind::SqlServer => Some(1433),
        DriverKind::Postgres => Some(5432),
        DriverKind::Sqlite | DriverKind::Fake => None,
    }
}

pub fn color(tag: ColorTag) -> Hsla {
    match tag {
        ColorTag::Red => c(0xe5534b),
        ColorTag::Orange => c(0xe08c3c),
        ColorTag::Yellow => c(0xd9c04a),
        ColorTag::Green => c(0x57ab5a),
        ColorTag::Blue => c(0x4c8fe0),
        ColorTag::Purple => c(0xa371f7),
        ColorTag::Gray => c(0x8b8f96),
    }
}
