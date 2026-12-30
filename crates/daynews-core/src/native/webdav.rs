// SPDX-License-Identifier: GPL-2.0-or-later
//! Experimental DAV session. Configuration and device identity are public; the WebDAV password stays in native credentials.
use super::*;
#[path = "webdav_diagnostics.rs"]
mod diagnostics;
#[path = "webdav_progress.rs"]
mod progress;
use daynews_db::webdav::{
    self as adapter,
    day_sync::{Identity, Replica, Space},
    day_sync_webdav::{
        WebDavStore,
        webdav::{Authentication, Client, Endpoint, Policy, http},
    },
};
pub use progress::{Progress, Stage, Warnings};
use serde::{Deserialize, Serialize};
use std::{cell::Cell, sync::Arc};
use zeroize::Zeroizing;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Disabled,
    Working,
    Ready,
    Restart,
    Failed,
    Attention,
    ReadOnly,
    Paused,
    DisconnectRestart,
}
#[derive(Clone, Default)]
pub struct Status {
    pub detail: Option<String>,
    pub folder: Option<String>,
    pub phase: Phase,
    pub endpoint: String,
    pub username: String,
    pub pending: u64,
    pub progress: Option<Progress>,
    pub warnings: Warnings,
    pub last_sync: Option<i64>,
    pub space_id: String,
    pub reqwest: bool,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default)]
    folder: Option<String>,
    #[serde(default)]
    identity: Option<Identity>,
    endpoint: String,
    username: String,
    reqwest: bool,
    seed: bool,
    // Persist the credential account separately from the movable iOS container path.
    #[serde(default)]
    credential_key: Option<String>,
    #[serde(default)]
    paused: bool,
    #[serde(default)]
    disconnect_backup: Option<String>,
}
impl Config {
    fn key(&self, directory: &std::path::Path) -> String {
        self.credential_key
            .clone()
            .unwrap_or_else(|| format!("webdav:{}", directory.display()))
    }
}
// Deliberately no Debug. This serialization is confined to the native secure store.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Secret {
    password: Zeroizing<String>,
}
thread_local! {
 static STATUS:Signal<Status>=Signal::new_in(day_reactive::Scope::root(),Status::default());
 static REPLICA:RefCell<Option<Replica>>=const{RefCell::new(None)};
 static INSTALLED:Cell<bool>=const{Cell::new(false)};
 static COUNT_SCHEDULED:Cell<bool>=const{Cell::new(false)};
 static MANUAL:Cell<bool>=const{Cell::new(false)};
 static LAST_ATTEMPT:Cell<Option<i64>>=const{Cell::new(None)};
 static FAILURES:Cell<u32>=const{Cell::new(0)};
 static IN_FLIGHT:RefCell<Option<futures_util::future::WeakShared<LocalBoxFuture<'static, bool>>>>=const{RefCell::new(None)};
 static BACKOFF:Cell<i64>=const{Cell::new(0)};
}
/// Device-local automatic WebDAV schedule, also used by cold background workers.
pub const INTERVAL_KEY: &str = "webdav.sync.interval_minutes";
pub const DEFAULT_INTERVAL_MINUTES: u32 = 15;
pub const INTERVAL_CHOICES: [u32; 5] = [1, 5, 15, 30, 60];

fn interval_seconds() -> i64 {
    let minutes = day_part_preferences::get(INTERVAL_KEY)
        .and_then(|value| value.parse::<u32>().ok())
        .filter(|value| INTERVAL_CHOICES.contains(value))
        .unwrap_or(DEFAULT_INTERVAL_MINUTES);
    i64::from(minutes) * 60
}

fn automatic_deadline(last: Option<i64>, backoff: i64, interval: i64) -> i64 {
    last.map_or(0, |last| last.saturating_add(interval))
        .max(backoff)
}

// A DNS lookup never reached the server. Retry at the recorded backoff instead
// of making a short network interruption cost a full successful polling interval.
fn interval_anchor(last: i64, dns_failed: bool) -> Option<i64> {
    (!dns_failed).then_some(last)
}

/// Earliest scheduled pass, respecting both the user's interval and server backoff.
pub fn next_attempt() -> Option<i64> {
    let deadline = automatic_deadline(
        LAST_ATTEMPT.with(Cell::get),
        BACKOFF.with(Cell::get),
        interval_seconds(),
    );
    (deadline > daynews_time::now_unix() && deadline < i64::MAX).then_some(deadline)
}

fn automatic_due() -> bool {
    automatic_deadline(
        LAST_ATTEMPT.with(Cell::get),
        BACKOFF.with(Cell::get),
        interval_seconds(),
    ) <= daynews_time::now_unix()
}

pub fn status() -> Signal<Status> {
    STATUS.with(|s| *s)
}
fn config_path() -> PathBuf {
    store_dir().join("experimental-webdav.json")
}
fn read_config() -> Result<Config, DbError> {
    let bytes = std::fs::read(config_path()).map_err(|_| DbError::driver("config.unavailable"))?;
    serde_json::from_slice(&bytes).map_err(|_| DbError::driver("config.invalid"))
}
fn key() -> Result<String, DbError> {
    Ok(read_config()?.key(&store_dir()))
}
fn failure() -> DbError {
    DbError::driver("news.webdav.setup_or_sync_failed")
}
fn endpoint(url: &str) -> Result<Endpoint, DbError> {
    Endpoint::new(url)
        .or_else(|_| Endpoint::loopback(url))
        .map_err(|_| failure())
}
fn make_client(
    url: &str,
    username: String,
    password: String,
    reqwest: bool,
    policy: Policy,
) -> Result<WebDavStore, DbError> {
    let session = http::Session::new();
    session.set_provider(if reqwest {
        http::Provider::Reqwest
    } else {
        http::Provider::Native
    });
    Ok(WebDavStore::new(
        Client::builder(endpoint(url)?)
            .policy(policy)
            .session(session)
            .authentication(Authentication::Basic { username, password })
            .build(),
    ))
}
/// Same per-device preference as day-piece-webdav-settings. Manual passes can run
/// before the settings view has ever been opened.
pub static MANUAL_LIMITED_NETWORKS: day_part_preferences::Pref<bool> =
    day_part_preferences::Pref::new("webdav.sync.manual_limited_networks", || true);

fn sync_policy(manual: bool) -> Policy {
    if manual && MANUAL_LIMITED_NETWORKS.get_untracked() {
        unrestricted_policy()
    } else {
        Policy::default()
    }
}

fn unrestricted_policy() -> Policy {
    Policy {
        allow_expensive: true,
        allow_constrained: true,
        ..Policy::default()
    }
}

async fn check_setup(client: &WebDavStore, create: bool) -> Result<(), DbError> {
    client
        .client()
        .check_app_folder(create)
        .await
        .map_err(|error| {
            use daynews_db::webdav::day_sync_webdav::webdav::Error;
            let reason = match &error.source {
                Error::Status { status, .. } | Error::Redirect { status, .. } => {
                    format!("HTTP {status}")
                }
                source => source.diagnostic_code(),
            };
            status().update(|s| s.detail = Some(format!("{} · {reason}", error.step.method())));
            failure()
        })
}
// Local writes depend on a validated replica and its journal, never server credentials.
// An iOS background launch may be unable to read Keychain until a later unlock.
async fn sync_client(
    config: Config,
    replica: &Replica,
    policy: Policy,
) -> Result<WebDavStore, DbError> {
    let id = config
        .identity
        .as_ref()
        .ok_or_else(|| DbError::driver("sync.identity"))?;
    if id.actor() != replica.actor() || id.space() != replica.space() {
        return Err(DbError::driver("sync.wrong_space"));
    }
    let secret = load_secret(config.key(&store_dir())).await?;
    make_client(
        &config.endpoint,
        config.username,
        secret.password.to_string(),
        config.reqwest,
        policy,
    )
    .map_err(|_| DbError::driver("config.invalid"))
}

async fn load_secret(key: String) -> Result<Secret, DbError> {
    #[cfg(any(target_os = "android", target_env = "ohos"))]
    let result = daynews_credentials::load(&key).await;
    #[cfg(not(any(target_os = "android", target_env = "ohos")))]
    let result = day_async::spawn_blocking(move || daynews_credentials::load(&key))
        .await
        .map_err(|_| DbError::driver("credential.unavailable"))?;
    let encoded = Zeroizing::new(
        result
            .map_err(|_| DbError::driver("credential.unavailable"))?
            .ok_or_else(|| DbError::driver("credential.missing"))?,
    );
    serde_json::from_str(&encoded).map_err(|_| DbError::driver("credential.invalid"))
}
/// Invoked by the shared secure field only when displaying or reusing this saved account.
/// Android and Harmony finish this local key-store read inline on the calling UI thread.
/// Other platforms load it on the blocking pool.
pub fn password_for_settings(endpoint: &str, username: &str) -> String {
    if endpoint.is_empty() || username.is_empty() {
        return String::new();
    }
    let saved = std::fs::read(config_path())
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Config>(&bytes).ok())
        .filter(|config| config.endpoint == endpoint && config.username == username);
    saved
        .and_then(|config| {
            futures_lite::future::block_on(load_secret(config.key(&store_dir()))).ok()
        })
        .map(|mut secret| std::mem::take(&mut *secret.password))
        .unwrap_or_default()
}

async fn save_secret(secret: Secret) -> Result<(), DbError> {
    save_secret_at(secret, key()?).await
}
async fn save_secret_at(secret: Secret, key: String) -> Result<(), DbError> {
    let value = Zeroizing::new(serde_json::to_string(&secret).map_err(|_| failure())?);
    #[cfg(any(target_os = "android", target_env = "ohos"))]
    let result = daynews_credentials::save(&key, &value);
    #[cfg(not(any(target_os = "android", target_env = "ohos")))]
    let result = day_async::spawn_blocking(move || daynews_credentials::save(&key, &value))
        .await
        .map_err(|_| failure())?;
    result.map_err(|_| failure())
}
fn save_config(c: &Config) -> Result<(), DbError> {
    let path = config_path();
    std::fs::create_dir_all(store_dir()).map_err(|_| failure())?;
    let tmp = path.with_extension("pending");
    std::fs::write(&tmp, serde_json::to_vec(c).map_err(|_| failure())?).map_err(|_| failure())?;
    std::fs::File::open(&tmp)
        .and_then(|f| f.sync_all())
        .map_err(|_| failure())?;
    std::fs::rename(tmp, &path).map_err(|_| failure())?;
    sync_directory(&store_dir())
}
// Admission is shared by the UI and OS cold-start entry points. A background-only session
// drops its worker before releasing this lock; a foreground session lends its existing actor.
static TRANSPORT: futures_util::lock::Mutex<()> = futures_util::lock::Mutex::new(());
type LibrarySession = (DatabaseWorker, Option<Replica>);
static LIBRARY_SESSION: futures_util::lock::Mutex<Option<LibrarySession>> =
    futures_util::lock::Mutex::new(None);

pub(super) async fn open_worker(path: PathBuf) -> Result<DatabaseWorker, DbError> {
    let mut session = LIBRARY_SESSION.lock().await;
    let worker = open_foreground(path).await?;
    *session = Some((worker.clone(), REPLICA.with(|r| r.borrow().clone())));
    Ok(worker)
}

async fn open_foreground(path: PathBuf) -> Result<DatabaseWorker, DbError> {
    let configured = config_path().exists();
    let result = open_worker_inner(path.clone()).await;
    if let Err(error) = &result {
        let detail = crate::activity::database_detail(error);
        if configured {
            status().update(|s| {
                s.phase = Phase::ReadOnly;
                s.detail = Some(detail.clone());
            });
        }
        let _ = day_async::spawn_blocking(move || {
            crate::activity::record("library_open", "", "error", &detail)
        })
        .await;
    }
    if configured && result.is_err() && path.is_file() {
        return DatabaseWorker::open(move || {
            let db = Db::open(&path)?;
            db.container
                .install_transaction_participant(adapter::RecoveryReadOnly)?;
            Ok(db.container)
        })
        .await;
    }
    result
}
async fn open_worker_inner(path: PathBuf) -> Result<DatabaseWorker, DbError> {
    if !config_path().exists() {
        let worker = DatabaseWorker::open(move || {
            let db = Db::open(&path)?;
            if adapter::is_installed(&db.container) {
                db.container
                    .install_transaction_participant(adapter::RecoveryReadOnly)?;
            }
            Ok(db.container)
        })
        .await?;
        if worker.read(|db| Ok(adapter::is_installed(db))).await? {
            status().update(|s| {
                s.phase = Phase::ReadOnly;
                s.detail = Some("config.missing".into());
            });
            let _ = day_async::spawn_blocking(|| {
                crate::activity::record("library_open", "", "error", "config.missing")
            })
            .await;
        }
        return Ok(worker);
    }
    let mut config = read_config()?;
    if let Some(name) = &config.disconnect_backup {
        // Filename is generated locally; never let a modified configuration select another path.
        if !name.starts_with("webdav-disconnect-")
            || !name.ends_with(".db")
            || name.contains(['/', '\\'])
        {
            return Err(failure());
        }
        let backup = store_dir().join(name);
        let backup_source = path.clone();
        let worker = DatabaseWorker::open(move || {
            let db = Db::open(&backup_source)?;
            if !backup.exists() {
                let pending = backup.with_extension("pending");
                if pending.exists() {
                    std::fs::remove_file(&pending).map_err(|_| failure())?;
                }
                db.container.backup_to(&pending)?;
                std::fs::File::open(&pending)
                    .and_then(|f| f.sync_all())
                    .map_err(|_| failure())?;
                std::fs::rename(&pending, &backup).map_err(|_| failure())?;
                sync_directory(backup.parent().ok_or_else(failure)?)?;
            }
            Ok(db.container)
        })
        .await?;
        worker.close().await?;
        let account = config.key(&store_dir());
        if !account.is_empty() {
            remove_secret(account).await?;
        }
        let worker = DatabaseWorker::open(move || {
            let db = Db::open(&path)?;
            adapter::detach(&db.container)?;
            Ok(db.container)
        })
        .await?;
        if std::fs::remove_file(config_path()).is_err() {
            worker.close().await?;
            return Err(failure());
        }
        status().set(Status::default());
        return Ok(worker);
    }
    // Public account details must remain available when a credential is missing or
    // expired, so the recovery UI can repair the existing enrollment.
    status().update(|s| {
        s.endpoint = config.endpoint.clone();
        s.folder.clone_from(&config.folder);
        s.username = config.username.clone();
        s.reqwest = config.reqwest;
        s.space_id = config
            .identity
            .as_ref()
            .map(|i| i.space().to_owned())
            .unwrap_or_default();
    });
    let replica = open_library(&path, &config).await?;
    if config.credential_key.is_none() {
        config.credential_key = Some(config.key(&store_dir()));
        if save_config(&config).is_err() {
            crate::activity::record("library_open", "", "warning", "config.save");
        }
    }
    update_pending(&replica).await;
    let worker = replica.worker();
    REPLICA.with(|r| *r.borrow_mut() = Some(replica));

    status().update(|s| {
        s.phase = if config.paused {
            Phase::Paused
        } else {
            Phase::Ready
        };
    });
    Ok(worker)
}
fn replica_error(error: day_sync::Error) -> DbError {
    match error {
        day_sync::Error::Database(e) => e,
        other => DbError::driver(other.to_string()),
    }
}

async fn open_library(path: &std::path::Path, config: &Config) -> Result<Replica, DbError> {
    let identity = config
        .identity
        .clone()
        .ok_or_else(|| DbError::driver("sync.identity"))?;
    identity
        .validate()
        .map_err(|_| DbError::driver("sync.identity"))?;
    let replica = adapter::open(path, Arc::new(identity), Arc::new(|_| Ok(())))
        .await
        .map_err(replica_error)?;
    if config.seed {
        adapter::seed(&replica).await.map_err(replica_error)?;
    }
    Ok(replica)
}

/// The same write participant and device identity must protect article imports in either mode.
pub(super) async fn background_session<F, Fut, T>(body: F) -> Result<T, DbError>
where
    F: FnOnce(DatabaseWorker, Option<Replica>) -> Fut,
    Fut: std::future::Future<Output = Result<T, DbError>>,
{
    let guard = LIBRARY_SESSION.lock().await;
    if let Some((worker, replica)) = &*guard {
        if replica.is_none() && worker.read(|db| Ok(adapter::is_installed(db))).await? {
            return Err(DbError::new(
                day_persistence::DbErrorKind::Deny,
                "news.webdav.read_only_recovery",
            ));
        }
        let session = (worker.clone(), replica.clone());
        drop(guard);
        return body(session.0, session.1).await;
    }
    let path = store_dir().join(crate::LIBRARY);
    if !path.is_file() {
        return Err(DbError::driver("library.uninitialized"));
    }
    let replica = if config_path().exists() {
        let config = read_config()?;
        if config.disconnect_backup.is_some() {
            return Err(failure());
        }
        Some(open_library(&path, &config).await?)
    } else {
        None
    };
    let worker = if let Some(r) = &replica {
        r.worker()
    } else {
        DatabaseWorker::open(move || {
            let db = Db::open(&path)?;
            if adapter::is_installed(&db.container) {
                return Err(failure());
            }
            Ok(db.container)
        })
        .await?
    };
    let result = body(worker.clone(), replica).await;
    worker.close().await?;
    drop(guard);
    result
}

pub(super) async fn pending_replica() -> Option<Replica> {
    LIBRARY_SESSION.lock().await.as_ref()?.1.clone()
}

/// Returns true when a WebDAV pass ran successfully. Interval and pause checks may skip it.
pub(super) async fn background_sync(replica: Replica, pending_only: bool) -> Result<bool, DbError> {
    let _transport = TRANSPORT.lock().await;
    let path = store_dir().join("webdav-diagnostics.json");
    let previous = diagnostics::last_attempt(&path);
    if previous.as_ref().is_some_and(|schedule| {
        automatic_deadline(
            interval_anchor(schedule.last, schedule.dns_failures > 0),
            schedule.retry_at.unwrap_or(0),
            interval_seconds(),
        ) > daynews_time::now_unix()
    }) {
        return Ok(false);
    }
    if pending_only {
        let pending = replica.worker().read(|db| {
            let pending = db.query_row::<(bool,)>("SELECT EXISTS(SELECT 1 FROM _day_sync_transactions WHERE local=1 AND published=0)",&[])?;
            Ok(pending.is_some_and(|(pending,)| pending))
        }).await?;
        if !pending {
            return Ok(false);
        }
    }
    let config = read_config()?;
    if config.paused || config.disconnect_backup.is_some() {
        return Ok(false);
    }
    let operation = if pending_only {
        "exit_sync"
    } else {
        "background_sync"
    };
    crate::activity::record(operation, "", "started", "");
    let reqwest = config.reqwest;
    let client = sync_client(config, &replica, sync_policy(false))
        .await
        .inspect_err(|e| {
            crate::activity::record(operation, "", "error", &crate::activity::database_detail(e))
        })?;
    let journal = diagnostics::Journal::begin(path, false, reqwest).await;
    let recording = diagnostics::RecordingStore::new(&client);
    // Leave remote cleanup to foreground passes. A short wake is for reading and
    // publishing library changes, and a cleanup backlog can need many DELETEs.
    let options = adapter::day_sync::SyncOptions {
        max_deletions: 0,
        ..Default::default()
    };
    let result = replica.sync_with_options(&recording, options).await;
    #[cfg(not(sync_progress_api))]
    apply_partial(&replica, &result).await;
    let metrics = recording.metrics(result.as_ref().ok());
    let failures = previous.map_or(1, |s| s.dns_failures + 1);
    let delay = retry_delay(result.as_ref().err(), failures);
    if let Some(journal) = journal {
        let snapshot = adapter::progress(&replica).await.ok();
        journal
            .finish(
                &result,
                snapshot.as_ref(),
                delay.map(|d| daynews_time::now_unix().saturating_add(d)),
                &recording,
            )
            .await;
    }
    match result {
        Ok(_) => {
            let (outcome, detail) = sync_activity(&result);
            crate::activity::record_sync(operation, outcome, &detail, &metrics);
            Ok(true)
        }
        Err(error) => {
            crate::activity::record_sync(
                operation,
                "error",
                &recording.failure_detail(&error),
                &metrics,
            );
            Err(failure())
        }
    }
}

/// Setup changes require restart so the participant is installed before exposing any writers.
/// Existing configurations cannot be overwritten by this action.
pub fn update_credentials(username: String, password: String, reqwest: bool) {
    let password = Zeroizing::new(password);
    if matches!(
        status().get_untracked().phase,
        Phase::Working | Phase::DisconnectRestart
    ) {
        return;
    }
    status().update(|s| {
        s.detail = None;
        s.phase = Phase::Working;
    });
    day_core::task(async move {
        let result = async {
            let _transport = TRANSPORT.lock().await;
            let mut config: Config =
                serde_json::from_slice(&std::fs::read(config_path()).map_err(|_| failure())?)
                    .map_err(|_| failure())?;
            let client = make_client(
                &config.endpoint,
                username.clone(),
                password.to_string(),
                reqwest,
                unrestricted_policy(),
            )?;
            check_setup(&client, false).await?;
            config.username = username;
            config.reqwest = reqwest;
            save_secret(Secret { password }).await?;
            save_config(&config)?;
            diagnostics::Journal::account_changed(store_dir().join("webdav-diagnostics.json"))
                .await;
            status().update(|s| {
                s.username = config.username;
                s.reqwest = config.reqwest;
            });
            Ok::<_, DbError>(())
        }
        .await;
        status().update(|s| {
            if result.is_err() && s.detail.is_none() {
                s.detail = Some("news.webdav.setup_or_sync_failed".into());
            }
            s.phase = if result.is_ok() {
                Phase::Restart
            } else {
                Phase::Failed
            }
        });
    });
}
pub fn prepare(
    url: String,
    folder: String,
    username: String,
    password: String,
    reqwest: bool,
    space_id: Option<String>,
) {
    let password = Zeroizing::new(password);
    if status().get_untracked().phase == Phase::Working {
        return;
    }
    status().update(|s| {
        s.detail = None;
        s.phase = Phase::Working;
    });
    day_core::task(async move {
        let result = async {
            let _transport = TRANSPORT.lock().await;
            if config_path().exists() {
                return Err(failure());
            }
            let client = make_client(
                &url,
                username.clone(),
                password.to_string(),
                reqwest,
                unrestricted_policy(),
            )?;
            check_setup(&client, !folder.is_empty()).await?;
            let seed = space_id.is_none();
            let identity = match space_id {
                Some(id) => {
                    let space = Space::fetch(&client, id.trim()).await.map_err(|e| {
                        status().update(|s| s.detail = Some(diagnostics::sync_detail(&e)));
                        failure()
                    })?;
                    if space.profile != adapter::PROFILE {
                        return Err(failure());
                    }
                    Identity::join(space).map_err(|_| failure())?
                }
                None => Identity::create_space_for(adapter::PROFILE).map_err(|_| failure())?,
            };
            let account = format!("webdav:device:{}", identity.actor());
            let config = Config {
                identity: Some(identity.clone()),
                endpoint: url,
                folder: Some(folder),
                username,
                reqwest,
                seed,
                credential_key: Some(account.clone()),
                paused: false,
                disconnect_backup: None,
            };
            save_secret_at(Secret { password }, account).await?;
            save_config(&config)?;
            diagnostics::Journal::account_changed(store_dir().join("webdav-diagnostics.json"))
                .await;
            status().update(|s| {
                s.space_id = identity.space().to_owned();
                s.endpoint = config.endpoint;
                s.folder = config.folder;
                s.username = config.username;
                s.reqwest = config.reqwest;
            });
            Ok::<_, DbError>(())
        }
        .await;
        status().update(|s| {
            if result.is_err() && s.detail.is_none() {
                s.detail = Some("news.webdav.setup_or_sync_failed".into());
            }
            s.phase = if result.is_ok() {
                Phase::Restart
            } else {
                Phase::Failed
            }
        });
    });
}
// The published engine can strand a validated partial batch when a later
// GET fails. Keep the transport failure visible and never mark it successful.
#[cfg(not(sync_progress_api))]
async fn apply_partial(r: &Replica, result: &Result<day_sync::SyncReport, day_sync::Error>) {
    if matches!(result, Err(day_sync::Error::Store(_)))
        && let Err(error) = r.apply_ready().await
    {
        crate::activity::record("sync", "", "error", &diagnostics::sync_detail(&error));
    }
}

fn sync_activity(result: &Result<day_sync::SyncReport, day_sync::Error>) -> (&'static str, String) {
    match result {
        Err(e) => ("error", diagnostics::sync_detail(e)),
        Ok(report) => {
            let warnings = Warnings::from_report(report);
            if warnings == Warnings::default() {
                ("completed", String::new())
            } else {
                (
                    "warning",
                    serde_json::to_string(&warnings).unwrap_or_default(),
                )
            }
        }
    }
}

async fn update_pending(replica: &Replica) {
    let count = adapter::pending_uploads(replica).await;
    status().update(|s| {
        s.warnings.counts_unavailable = count.is_err();
        if let Ok(n) = count {
            s.pending = n;
        }
    });
}

pub fn request_soon() {
    if start_sync(false).is_some()
        || !REPLICA.with(|r| r.borrow().is_some())
        || COUNT_SCHEDULED.with(|c| c.replace(true))
    {
        return;
    }
    // A bulk edit may trigger many requests while the automatic interval is running.
    day_core::task(async {
        day_core::sleep(250).await;
        COUNT_SCHEDULED.with(|c| c.set(false));
        let replica = REPLICA.with(|r| r.borrow().clone());
        if let Some(r) = replica
            && status().get_untracked().phase != Phase::Working
        {
            update_pending(&r).await;
        }
    });
}
pub fn sync_now() {
    let _ = start_sync(true);
}

/// Join the current pass instead of opening a competing session. The detached task owns
/// another clone, so timing out a refresh does not cancel in-flight sync.
pub(super) async fn before_refresh(manual: bool) -> bool {
    let complete = match start_sync(manual) {
        Some(pass) => wait_for_pass(pass, day_core::sleep(10_000)).await,
        None => match status().get_untracked().phase {
            Phase::Disabled => true,
            Phase::Ready if !manual => !refresh::refresh_sync_pending(),
            _ => false,
        },
    };
    refresh::set_sync_pending(!complete);
    complete
}

async fn wait_for_pass(
    pass: impl std::future::Future<Output = bool>,
    timeout: impl std::future::Future<Output = ()>,
) -> bool {
    futures_util::pin_mut!(pass, timeout);
    match futures_util::future::select(pass, timeout).await {
        futures_util::future::Either::Left((complete, _)) => complete,
        futures_util::future::Either::Right(_) => false,
    }
}

fn start_sync(manual: bool) -> Option<Shared<LocalBoxFuture<'static, bool>>> {
    if let Some(pass) =
        IN_FLIGHT.with(|slot| slot.borrow().as_ref().and_then(|pass| pass.upgrade()))
    {
        if manual {
            MANUAL.with(|m| m.set(true));
        }
        return Some(pass);
    }
    if !manual && !automatic_due() {
        return None;
    }
    if matches!(
        status().get_untracked().phase,
        Phase::Working
            | Phase::Restart
            | Phase::Paused
            | Phase::ReadOnly
            | Phase::DisconnectRestart
    ) {
        return None;
    }
    let r = REPLICA.with(|r| r.borrow().clone())?;
    status().update(|s| {
        s.detail = None;
        s.phase = Phase::Working;
        s.progress = Some(Progress::default());
        s.warnings = Warnings::default();
    });
    let diagnostic_path = store_dir().join("webdav-diagnostics.json");
    let reqwest = status().get_untracked().reqwest;
    MANUAL.with(|m| m.set(manual));
    let pass = async move {
        let _transport = TRANSPORT.lock().await;
        update_pending(&r).await;
        if !MANUAL.with(Cell::get) {
            let read_path = diagnostic_path.clone();
            if let Ok(Some(schedule)) =
                day_async::spawn_blocking(move || diagnostics::last_attempt(&read_path)).await
            {
                LAST_ATTEMPT
                    .with(|n| n.set(interval_anchor(schedule.last, schedule.dns_failures > 0)));
                if schedule.dns_failures > 0 {
                    FAILURES.with(|n| n.set(n.get().max(schedule.dns_failures)));
                }
                BACKOFF.with(|n| n.set(schedule.retry_at.unwrap_or(0)));
                if !MANUAL.with(Cell::get) && !automatic_due() {
                    status().update(|s| {
                        s.progress = None;
                        s.detail = schedule.detail;
                        s.warnings = Warnings {
                            counts_unavailable: s.warnings.counts_unavailable,
                            ..schedule.warnings
                        };
                        s.phase = match schedule.retry_at {
                            Some(i64::MAX) => Phase::Attention,
                            Some(_) => Phase::Failed,
                            None => {
                                if schedule.complete {
                                    s.last_sync = Some(schedule.last);
                                }
                                Phase::Ready
                            }
                        };
                    });
                    IN_FLIGHT.with(|slot| slot.borrow_mut().take());
                    refresh::set_sync_pending(!schedule.complete);
                    return schedule.complete;
                }
            }
        }
        let manual = MANUAL.with(Cell::get);
        let client = async { sync_client(read_config()?, &r, sync_policy(manual)).await }.await;
        let c = match client {
            Ok(client) => client,
            Err(error) => {
                let temporary = matches!(
                    error.message.as_str(),
                    "credential.unavailable" | "config.unavailable"
                );
                let detail = crate::activity::database_detail(&error);
                BACKOFF.with(|n| {
                    n.set(if temporary {
                        daynews_time::now_unix() + 60
                    } else {
                        i64::MAX
                    })
                });
                status().update(|s| {
                    s.detail = Some(detail.clone());
                    s.progress = None;
                    s.phase = if temporary {
                        Phase::Failed
                    } else {
                        Phase::Attention
                    };
                });
                refresh::set_sync_pending(true);
                IN_FLIGHT.with(|slot| slot.borrow_mut().take());
                let _ = day_async::spawn_blocking(move || {
                    crate::activity::record("sync", "", "error", &detail)
                })
                .await;
                return false;
            }
        };
        let journal = diagnostics::Journal::begin(diagnostic_path, manual, reqwest).await;
        let before = refresh::active_feeds(&r.worker()).await;
        let recording = diagnostics::RecordingStore::new(&c);
        let result = progress::run(&r, &recording).await;
        #[cfg(not(sync_progress_api))]
        apply_partial(&r, &result).await;
        let metrics = recording.metrics(result.as_ref().ok());
        let (outcome, detail) = match &result {
            Err(error) => ("error", recording.failure_detail(error)),
            Ok(_) => sync_activity(&result),
        };
        let _ = day_async::spawn_blocking(move || {
            crate::activity::record_sync("sync", outcome, &detail, &metrics)
        })
        .await;
        let after = refresh::active_feeds(&r.worker()).await;
        let mut warnings = result
            .as_ref()
            .map(Warnings::from_report)
            .unwrap_or_default();
        let failures = FAILURES.with(|n| {
            let count = if result.is_ok() {
                0
            } else {
                n.get().saturating_add(1)
            };
            n.set(count);
            count
        });
        let delay = retry_delay(result.as_ref().err(), failures);
        let snapshot = adapter::progress(&r).await;
        warnings.counts_unavailable = snapshot.is_err();
        let complete = result.is_ok()
            && !warnings.incomplete()
            && snapshot.as_ref().is_ok_and(|v| v.pending_uploads == 0);
        let dns_failed = result.as_ref().is_err_and(diagnostics::dns_failure);
        LAST_ATTEMPT.with(|n| n.set(interval_anchor(daynews_time::now_unix(), dns_failed)));
        let next = delay
            .map(|seconds| daynews_time::now_unix().saturating_add(seconds))
            .unwrap_or(i64::MAX);
        BACKOFF.with(|n| n.set(if result.is_ok() { 0 } else { next }));
        status().update(|s| {
            s.progress = None;
            s.warnings = warnings;
            s.detail = result.as_ref().err().map(diagnostics::sync_detail);
            if let Ok(v) = &snapshot {
                s.pending = v.pending_uploads;
            }
            s.phase = if result.is_ok() {
                s.last_sync = Some(daynews_time::now_unix());
                Phase::Ready
            } else if delay.is_none() {
                Phase::Attention
            } else {
                Phase::Failed
            };
        });
        if let Some(journal) = journal {
            journal
                .finish(
                    &result,
                    snapshot.as_ref().ok(),
                    delay.map(|_| next),
                    &recording,
                )
                .await;
        }
        IN_FLIGHT.with(|slot| slot.borrow_mut().take());
        refresh::set_sync_pending(!complete);
        if let (Ok(before), Ok(after)) = (before, after) {
            let existing: HashSet<_> = before.into_iter().map(|(id, _)| id).collect();
            refresh::received_subscriptions(
                after
                    .into_iter()
                    .map(|(id, _)| id)
                    .filter(|id| !existing.contains(id)),
            );
        }
        complete
    }
    .boxed_local()
    .shared();
    IN_FLIGHT.with(|slot| *slot.borrow_mut() = pass.downgrade());
    let driver = pass.clone();
    day_core::task(async move {
        driver.await;
    });
    Some(pass)
}
pub(super) fn install() {
    if INSTALLED.with(|i| i.replace(true)) {
        return;
    }
    day_core::task(async {
        let _ = ready_worker().await;
        loop {
            let _ = start_sync(false);
            day_core::sleep(5_000).await;
        }
    });
}

// Retry-After is a lower bound. Permanent/security failures require explicit user retry;
// request_soon cannot defeat server backoff. A manual Sync Now remains available.
fn retry_delay(error: Option<&adapter::day_sync::Error>, failures: u32) -> Option<i64> {
    use adapter::day_sync::{Error as E, StoreErrorKind as K};
    let Some(error) = error else {
        return Some(interval_seconds());
    };
    let backoff = (15_i64.saturating_mul(1_i64 << failures.min(6))).min(900);
    match error {
        E::WrongSpace
        | E::UnsupportedFormat
        | E::Retired
        | E::Fork
        | E::WrongEndpoint
        | E::RemoteHistoryMissing
        | E::InvalidWire
        | E::Limit => None,
        E::Database(e)
            if !matches!(
                e.kind,
                day_persistence::DbErrorKind::Busy | day_persistence::DbErrorKind::Cancelled
            ) =>
        {
            None
        }
        E::Store(s) => match s.kind {
            K::Unauthorized | K::InsufficientStorage | K::Limit | K::Invalid => None,
            K::Forbidden if failures >= 3 => None,
            _ => Some(s.retry_after.map_or(backoff, |wait| {
                backoff.max(wait.as_secs().min(i64::MAX as u64) as i64)
            })),
        },
        E::Integrity | E::RemoteObjectsRejected { .. } if failures >= 3 => None,
        _ => Some(backoff),
    }
}

async fn remove_secret(account: String) -> Result<(), DbError> {
    #[cfg(any(target_os = "android", target_env = "ohos"))]
    let result = daynews_credentials::remove(&account);
    #[cfg(not(any(target_os = "android", target_env = "ohos")))]
    let result = day_async::spawn_blocking(move || daynews_credentials::remove(&account))
        .await
        .map_err(|_| failure())?;
    result.map_err(|_| failure())
}

pub fn pause(paused: bool) {
    if matches!(
        status().get_untracked().phase,
        Phase::Working | Phase::ReadOnly | Phase::DisconnectRestart
    ) {
        return;
    }
    let result = (|| {
        let mut config: Config =
            serde_json::from_slice(&std::fs::read(config_path()).map_err(|_| failure())?)
                .map_err(|_| failure())?;
        config.paused = paused;
        save_config(&config)
    })();
    status().update(|s| {
        s.phase = if result.is_err() {
            Phase::Attention
        } else if paused {
            Phase::Paused
        } else {
            Phase::Ready
        }
    });
    if !paused && result.is_ok() {
        request_soon();
    }
}

/// Persist intent first. Startup completes backup, key removal and transactional detach in
/// that order; a crash retries the same backup name. Local data and archived unsent records stay.
pub fn disconnect() {
    if matches!(
        status().get_untracked().phase,
        Phase::Working | Phase::DisconnectRestart
    ) {
        return;
    }
    let result = (|| {
        let bytes = std::fs::read(config_path()).ok();
        let mut config = disconnect_config(bytes.as_deref());
        if config.disconnect_backup.is_none() {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| failure())?
                .as_nanos();
            config.disconnect_backup = Some(format!("webdav-disconnect-{stamp}.db"));
        }
        save_config(&config)
    })();
    status().update(|s| {
        s.phase = if result.is_ok() {
            Phase::DisconnectRestart
        } else {
            Phase::Attention
        }
    });
}

// A missing or corrupt public configuration must not trap a readable library forever.
// An unknown credential account is deliberately left alone; never guess which key to remove.
fn disconnect_config(bytes: Option<&[u8]>) -> Config {
    bytes
        .and_then(|b| serde_json::from_slice(b).ok())
        .unwrap_or(Config {
            identity: None,
            endpoint: String::new(),
            folder: None,
            username: String::new(),
            reqwest: false,
            seed: false,
            credential_key: Some(String::new()),
            paused: true,
            disconnect_backup: None,
        })
}

fn sync_directory(path: &std::path::Path) -> Result<(), DbError> {
    #[cfg(unix)]
    std::fs::File::open(path)
        .and_then(|f| f.sync_all())
        .map_err(|_| failure())?;
    #[cfg(not(unix))]
    let _ = path; // Windows has no portable directory fsync through std::fs.
    Ok(())
}

#[cfg(test)]
mod retry_tests {
    use super::*;
    #[test]
    fn manual_sync_can_reach_webdav_on_a_constrained_cellular_path() {
        use daynews_db::webdav::day_sync_webdav::webdav::ResourcePath;
        use http::simulation::{Conditions, Reply, Simulation};

        // Synthetic transport reproducing the two iOS network flags without contacting a server.
        day_part_preferences::install_store(day_part_preferences::MemoryStore::default());
        let sim = Simulation::new();
        sim.set_conditions(Conditions {
            network: http::NetworkConditions {
                expensive: Some(true),
                constrained: Some(true),
            },
            ..Conditions::default()
        });
        sim.handle(|_, _| true, |_| Ok(Reply::new(200, b"fixture")));
        let request = |manual| {
            let session = http::Session::new();
            session.set_simulation(Some(sim.clone()));
            let client = Client::builder(Endpoint::new("https://fixture.invalid/dav/").unwrap())
                .session(session)
                .policy(sync_policy(manual))
                .build();
            futures_lite::future::block_on(client.get(&ResourcePath::root(), None))
        };
        assert_eq!(request(true).unwrap().body, b"fixture");
        assert_eq!(
            request(false).unwrap_err().diagnostic_code(),
            "network.expensive"
        );
        MANUAL_LIMITED_NETWORKS.set(false);
        assert_eq!(
            request(true).unwrap_err().diagnostic_code(),
            "network.expensive"
        );
        assert_eq!(sim.requests().len(), 1);
    }

    #[test]
    fn only_manual_sync_can_use_limited_networks() {
        day_part_preferences::install_store(day_part_preferences::MemoryStore::default());
        let flags = |manual| {
            let policy = sync_policy(manual);
            (policy.allow_expensive, policy.allow_constrained)
        };
        assert_eq!(flags(true), (true, true));
        assert_eq!(flags(false), (false, false));
        MANUAL_LIMITED_NETWORKS.set(false);
        assert_eq!(flags(true), (false, false));
        assert_eq!(flags(false), (false, false));
        MANUAL_LIMITED_NETWORKS.reset();
        assert_eq!(flags(true), (true, true));
    }

    #[test]
    fn local_journal_opens_without_server_or_keychain_and_rejects_wrong_identity() {
        crate::native::tests::wait(async {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("test.db");
            let mut config = Config {
                identity: Some(Identity::create_space_for(adapter::PROFILE).unwrap()),
                endpoint: "https://fixture.invalid/".into(),
                folder: None,
                username: String::new(),
                credential_key: None,
                seed: false,
                reqwest: false,
                paused: false,
                disconnect_backup: None,
            };
            let replica = open_library(&path, &config).await.unwrap();
            replica
                .worker()
                .write(|container| {
                    let db = Db {
                        container: container.clone(),
                    };
                    db.add_feed("https://fixture.invalid/test", "Synthetic feed", None);
                    Ok(())
                })
                .await
                .unwrap();
            assert!(adapter::pending_uploads(&replica).await.unwrap() > 0);
            config.identity = Some(Identity::create_space_for(adapter::PROFILE).unwrap());
            assert!(
                matches!(sync_client(config.clone(), &replica, sync_policy(false)).await, Err(e) if e.message == "sync.wrong_space")
            );
            replica.close().await.unwrap();
            drop(replica);
            assert!(
                matches!(open_library(&path, &config).await, Err(e) if e.message == "sync.wrong_space")
            );
        });
    }

    #[test]
    fn paused_sync_is_visible_until_refresh_can_proceed_without_pending_state() {
        IN_FLIGHT.with(|slot| slot.borrow_mut().take());
        status().update(|s| s.phase = Phase::Paused);
        crate::native::tests::wait(async {
            assert!(!before_refresh(true).await);
            assert!(refresh::refresh_sync_pending());
            status().update(|s| s.phase = Phase::Disabled);
            assert!(before_refresh(false).await);
            assert!(!refresh::refresh_sync_pending());
        });
    }

    #[test]
    fn refresh_and_manual_requests_join_one_existing_pass() {
        let executions = Rc::new(Cell::new(0));
        let count = executions.clone();
        let driver = async move {
            count.set(count.get() + 1);
            true
        }
        .boxed_local()
        .shared();
        IN_FLIGHT.with(|slot| *slot.borrow_mut() = driver.downgrade());
        // Joining must also work while the phase is Working and retry backoff is set.
        status().update(|s| {
            s.detail = None;
            s.phase = Phase::Working;
        });
        BACKOFF.with(|n| n.set(i64::MAX));
        let manual = start_sync(true).unwrap();
        let automatic = start_sync(false).unwrap();
        crate::native::tests::wait(async {
            assert!(manual.await);
            assert!(automatic.await);
            assert!(driver.await);
        });
        assert_eq!(executions.get(), 1);
        IN_FLIGHT.with(|slot| slot.borrow_mut().take());
        BACKOFF.with(|n| n.set(0));
    }

    #[test]
    fn timeout_releases_refresh_without_cancelling_sync_and_late_completion_is_shared() {
        use std::future::{pending, poll_fn, ready};
        use std::task::Poll;
        let finish = Rc::new(Cell::new(false));
        let gate = finish.clone();
        let driver = poll_fn(move |_| {
            if gate.get() {
                Poll::Ready(true)
            } else {
                Poll::Pending
            }
        })
        .boxed_local()
        .shared();
        crate::native::tests::wait(async {
            assert!(!wait_for_pass(driver.clone(), ready(())).await);
            assert!(driver.peek().is_none());
            finish.set(true);
            assert!(wait_for_pass(driver.clone(), pending()).await);
            assert!(driver.await);
            // Failed sync returns immediately, without waiting for the time budget.
            assert!(!wait_for_pass(ready(false), pending()).await);
        });
    }

    #[test]
    fn automatic_triggers_share_the_interval_and_honor_longer_server_backoff() {
        assert_eq!(
            automatic_deadline(interval_anchor(100, true), 130, 900),
            130
        );
        assert_eq!(
            automatic_deadline(interval_anchor(100, false), 130, 900),
            1000
        );
        assert_eq!(
            automatic_deadline(interval_anchor(100, true), 1900, 900),
            1900
        );
        assert_eq!(automatic_deadline(None, 0, 900), 0);
        assert_eq!(automatic_deadline(Some(100), 0, 900), 1000);
        assert_eq!(automatic_deadline(Some(100), 1300, 900), 1300);
        assert_eq!(automatic_deadline(Some(100), i64::MAX, 60), i64::MAX);
        // A preference edit immediately changes the deadline relative to the same last pass.
        assert_eq!(automatic_deadline(Some(100), 0, 60), 160);
    }

    #[test]
    fn public_identity_is_configuration_and_secure_entry_is_only_server_password() {
        let id = Identity::create_space_for(adapter::PROFILE).unwrap();
        let config = Config {
            identity: Some(id.clone()),
            endpoint: "https://fixture.invalid/".into(),
            folder: None,
            username: "fixture".into(),
            reqwest: false,
            seed: true,
            credential_key: Some("fixture-account".into()),
            paused: false,
            disconnect_backup: None,
        };
        let encoded = serde_json::to_vec(&config).unwrap();
        let restored: Config = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(restored.identity, Some(id));
        let secret = Secret {
            password: Zeroizing::new("synthetic-server-password".into()),
        };
        let encoded_secret = serde_json::to_value(&secret).unwrap();
        assert_eq!(encoded_secret.as_object().unwrap().len(), 1);
        assert!(
            serde_json::from_str::<Secret>(
                r#"{"password":"synthetic","identity":"old-private-key","pending":null}"#
            )
            .is_err()
        );
        assert!(
            !String::from_utf8(encoded)
                .unwrap()
                .contains("synthetic-server-password")
        );
    }
    #[test]
    fn orphaned_configuration_can_detach_without_guessing_a_credential() {
        for bytes in [None, Some(b"invalid configuration".as_slice())] {
            let config = disconnect_config(bytes);
            assert!(config.key(std::path::Path::new("synthetic")).is_empty());
            assert!(config.paused);
        }
        let bytes = br#"{"endpoint":"https://fixture.invalid/","username":"synthetic","reqwest":false,"seed":false,"credential_key":"known-account"}"#;
        assert_eq!(
            disconnect_config(Some(bytes)).credential_key.as_deref(),
            Some("known-account")
        );
    }
    #[test]
    fn credential_account_survives_serialized_container_relocation() {
        let mut config: Config = serde_json::from_str(r#"{"endpoint":"https://fixture.invalid/dav/","username":"synthetic","reqwest":false,"seed":false}"#).unwrap();
        let old = std::path::Path::new("/container/old-id/Library/Application Support/demo");
        let new = std::path::Path::new("/container/new-id/Library/Application Support/demo");
        let legacy_account = config.key(old);
        config.credential_key = Some(legacy_account.clone());
        let restored: Config =
            serde_json::from_slice(&serde_json::to_vec(&config).unwrap()).unwrap();
        assert_eq!(restored.key(new), legacy_account);
        config.credential_key = Some("webdav:device:synthetic-independent-id".into());
        let restored: Config =
            serde_json::from_slice(&serde_json::to_vec(&config).unwrap()).unwrap();
        assert_eq!(restored.key(old), restored.key(new));
        assert_ne!(restored.key(new), legacy_account);
    }
    #[test]
    fn backoff_respects_server_and_pauses_credentials_or_history_loss() {
        use adapter::day_sync::{Error as E, StoreError, StoreErrorKind as K};
        let throttle = E::Store(
            StoreError::new(K::Unavailable).retry_after(Some(std::time::Duration::from_secs(120))),
        );
        assert_eq!(retry_delay(Some(&throttle), 1), Some(120));
        assert_eq!(retry_delay(Some(&E::Busy), 100), Some(900));
        assert_eq!(retry_delay(Some(&E::RemoteHistoryMissing), 1), None);
        assert_eq!(
            retry_delay(Some(&E::Store(StoreError::new(K::Unauthorized))), 1),
            None
        );
        assert_eq!(
            retry_delay(
                Some(&E::Database(DbError::driver("sync.retention_limit"))),
                1
            ),
            None
        );
        assert_eq!(retry_delay(None, 0), Some(interval_seconds()));
    }
}
