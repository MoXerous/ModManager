//! أوامر IPC. هذا الملف جسر رقيق فقط: لا منطق عمل هنا، المنطق كله في mm-core.
//! مسارات الملفات من الـwebview إدخال غير موثوق: تُحلَّل وتُتحقَّق قبل أي I/O.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use crate::dto::{
    AppInfo, AppPathsDto, CheckUpdatesRequest, ContentWarningDto, CreateInstancePlanDto,
    CreateInstanceRequest, CreateRecoveryDto, CurseForgeKeyDto, DownloadHistoryEntryDto,
    DownloadHistoryQueryDto, ErrorCode, InstallPlanDto, InstallRequest, InstallResultDto,
    InstanceSnapshotDto, InstanceSummaryDto, IpcError, LinkInstanceRequest, LocalFactDto,
    LockEntryDto, PlanEntryDto, PlanSummaryDto, PreviewEntryDto, PreviewToggleDto, ProjectDto,
    ProjectVersionDto, RemoveEntryDto, RemoveExecuteRequestDto, RemovePlanDto,
    RemovePreviewRequestDto, RemoveResultDto, RemoveRunDto, SearchPageDto, SearchQueryDto,
    TogglePlanDto, ToggleResultDto, UpdatePreviewDto, ValidationReportDto, WarningDto,
};
use crate::state::AppState;
use mm_core::db::Db;
use mm_core::downloader::{ItemProgress, JournalOp};
use mm_core::instances::remove::RemoveCandidate;

/// `.mrpack` install commands. The whole module is the bridge: the format's
/// decisions live in `mm_core::modpack` (see the module's own docs).
pub mod pack;

/// F-113..F-115/F-118: dated backups, restore, and the read-only world preview.
pub mod backup;

/// F-181: the read-only preview of the old application's data.
pub mod legacy;

/// Dynamic Modrinth tag metadata: cache read and one startup refresh.
pub mod metadata;

/// F-145: the unified, read-only operations view across kinds.
pub mod operations;

/// F-168: the content watcher bridge.
pub mod watch;

pub mod target;
/// F-121..F-124: plan, confirm and apply updates.
pub mod updates;
use mm_core::journal::{JournalError, OperationKind, OperationRecord};
use tauri_plugin_opener::OpenerExt;

/// Walks the core error enums variant by variant: collapsing them into
/// `internal` would show the user a generic failure for something we can
/// explain precisely.
fn db_error(e: &mm_core::db::DbError) -> IpcError {
    use mm_core::db::DbError as D;
    match e {
        // The user must update or downgrade; retrying changes nothing.
        D::NewerSchema { .. } => IpcError::new(ErrorCode::NewerSchema, e),
        // F-137: a held lock is its own state: wait, or close the other copy.
        D::Busy => IpcError::new(ErrorCode::DatabaseBusy, e),
        // F-138: the message already names the stage and the versions.
        D::MigrationFailed { .. } => IpcError::new(ErrorCode::MigrationFailed, e),
        D::Io(_) => IpcError::io(e),
        // Migration and WAL failures are our setup, not the user's action.
        D::Wal(_) | D::Migration(_) | D::Sql(_) => IpcError::internal(e),
    }
}

fn metadata_error(e: &mm_core::instances::metadata::MetadataError) -> IpcError {
    use mm_core::instances::metadata::MetadataError as M;
    match e {
        M::NewerSchema { .. } => IpcError::new(ErrorCode::NewerSchema, e),
        M::Atomic(_) | M::Io(_) => IpcError::io(e),
        // A corrupt or truncated file is bad input for the reader, not a bug.
        M::NulByte | M::TooLarge { .. } => IpcError::invalid_input(e),
        M::Parse(_) | M::MissingField(_) => IpcError::internal(e),
    }
}

/// The instance-row errors in one place: `list` raises them directly and
/// `registry_error` wraps them, so the two cannot drift apart.
fn row_error(e: &mm_core::db::instances::InstanceRowError) -> IpcError {
    use mm_core::db::instances::InstanceRowError as R;
    match e {
        R::DuplicatePath(_) => IpcError::invalid_input(e),
        // A folder that is not there any more is a different answer from one
        // that was never valid, and the UI shows them differently.
        R::UnresolvablePath { source, .. } if source.kind() == std::io::ErrorKind::NotFound => {
            IpcError::new(ErrorCode::NotFound, e)
        }
        R::UnresolvablePath { .. } => IpcError::invalid_input(e),
        R::InvalidSource(_) => IpcError::internal(e),
        R::Db(db) => db_error(db),
    }
}

fn registry_error(e: &mm_core::instances::registry::RegistryError) -> IpcError {
    use mm_core::instances::registry::RegistryError as E;
    match e {
        // The request cannot be satisfied as stated.
        E::RootNotEmpty(_)
        | E::AlreadyAnInstance(_)
        | E::RootIsFile(_)
        | E::RelativeRoot(_)
        | E::UnsafeName(_) => IpcError::invalid_input(e),
        E::Io(_) => IpcError::io(e),
        E::Row(r) => row_error(r),
        E::Metadata(m) => metadata_error(m),
        E::Journal(j) => journal_error(j),
        // Rollback did not finish; the on-disk state is indeterminate.
        E::RolledBack(_, _) => IpcError::internal(e),
    }
}

fn journal_error(e: &mm_core::journal::JournalError) -> IpcError {
    use mm_core::journal::JournalError as J;
    match e {
        // The operation id was not one of ours, so the request was malformed.
        J::NotCanonicalId | J::ItemMissing(_) | J::DuplicateItem(_) => IpcError::invalid_input(e),
        // A record that is no longer there is a stale row, not a broken disk:
        // the user's fix is Refresh.
        J::NotFound => IpcError::new(ErrorCode::NotFound, e),
        // A state or counter that does not add up is our bookkeeping, not the
        // user's request — retrying the same action will hit it again. The
        // schema and the pack block are the same kind of thing: the record on
        // disk says something this build does not understand, and no answer
        // the user gives will change that.
        J::IllegalOperationTransition { .. }
        | J::IllegalItemTransition { .. }
        | J::CounterMismatch(_)
        | J::UnsupportedSchema { .. }
        | J::KindPackMismatch { .. } => IpcError::internal(e),
        J::Io(_) => IpcError::io(e),
    }
}

fn summary(row: &mm_core::db::instances::InstanceRow) -> InstanceSummaryDto {
    use crate::dto::InstanceSourceDto;
    InstanceSummaryDto {
        id: row.id.clone(),
        name: row.name.clone(),
        path: row.path.to_string_lossy().into_owned(),
        minecraft_root: row.minecraft_root.to_string_lossy().into_owned(),
        minecraft_version: row.minecraft_version.clone(),
        loader: row.loader.clone(),
        source: match row.source {
            mm_core::db::instances::InstanceSource::Managed => InstanceSourceDto::Managed,
            mm_core::db::instances::InstanceSource::Manual => InstanceSourceDto::Manual,
            mm_core::db::instances::InstanceSource::Adopted => InstanceSourceDto::Adopted,
        },
        // One cheap stat per row, inside spawn_blocking. The row is listed
        // either way; this only tells the screen to show it as needing
        // attention.
        path_missing: !row.path.is_dir(),
        scanned_at: row.scanned_at,
    }
}

/// `now()` in one place so a create and its plan cannot disagree.
fn epoch_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[tauri::command]
pub fn app_info() -> AppInfo {
    mm_core::app_info().into()
}

/// F-151: the roots this process resolved and the state of its database.
///
/// One command, not four: the screen shows one card, and a half-read set of
/// paths would be worse than none.
#[tauri::command]
pub async fn app_paths(state: tauri::State<'_, AppState>) -> Result<AppPathsDto, IpcError> {
    app_paths_with(state.inner()).await
}

/// The body of `app_paths` with the state as a parameter.
///
/// The database path is the file this process actually opened, not a path
/// rebuilt from the roots: in production they are the same, and in a test they
/// are allowed to differ.
pub(crate) async fn app_paths_with(state: &AppState) -> Result<AppPathsDto, IpcError> {
    let (db_file, db_version) = state
        .with_db(|db| {
            let version = db.user_version().map_err(|e| db_error(&e))?;
            Ok((db.path().to_path_buf(), version))
        })
        .await?;
    let paths = state.paths();
    Ok(AppPathsDto {
        data: paths.data_dir().to_string_lossy().into_owned(),
        config: paths.config_dir().to_string_lossy().into_owned(),
        cache: paths.cache_dir().to_string_lossy().into_owned(),
        logs: paths.logs_dir().to_string_lossy().into_owned(),
        db_file: db_file.to_string_lossy().into_owned(),
        // A missing file is 0, not an error: the database can be removed
        // between calls, and the screen still has a card to show.
        db_bytes: std::fs::metadata(&db_file).map(|m| m.len()).unwrap_or(0),
        db_version,
        app_version: mm_core::app_info().version.to_string(),
    })
}

/// F-151: opens one of the app's own roots in the system file manager.
///
/// `kind` selects a root; the path itself is resolved here and never comes
/// from the webview (§5.2). Anything else is a typed refusal, not a silent
/// no-op.
#[tauri::command]
pub async fn open_app_folder(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    kind: String,
) -> Result<(), IpcError> {
    let folder = app_folder_path(state.paths(), &kind)?;
    tauri::async_runtime::spawn_blocking(move || {
        app.opener()
            .open_path(folder.to_string_lossy().into_owned(), None::<&str>)
    })
    .await
    .map_err(|e| IpcError::internal(e.to_string()))?
    .map_err(IpcError::io)
}

/// The four roots the open action is allowed to reach, resolved from `Paths`.
pub(crate) fn app_folder_path(
    paths: &mm_core::paths::Paths,
    kind: &str,
) -> Result<PathBuf, IpcError> {
    let folder = match kind {
        "data" => paths.data_dir(),
        "config" => paths.config_dir(),
        "cache" => paths.cache_dir(),
        "logs" => paths.logs_dir(),
        other => {
            return Err(IpcError::invalid_input(format!(
                "unknown folder kind: {other}"
            )))
        }
    };
    Ok(folder.to_path_buf())
}

#[tauri::command]
pub async fn search_projects(
    state: tauri::State<'_, AppState>,
    query: SearchQueryDto,
) -> Result<SearchPageDto, IpcError> {
    let provider = crate::providers::build(state.inner(), &query.provider)?;
    search_with(provider.as_ref(), query).await
}

/// The body of `search_projects`, with the provider as a parameter so a test
/// can point a real client at wiremock without the selector's environment.
pub(crate) async fn search_with(
    provider: &dyn mm_core::providers::Provider,
    query: SearchQueryDto,
) -> Result<SearchPageDto, IpcError> {
    let page = provider
        .search(&query.to_core())
        .await
        .map_err(|e| IpcError::from_provider(&e))?;
    Ok(SearchPageDto {
        hits: page
            .hits
            .iter()
            .map(|p| ProjectDto::from_core(p, provider.provider_id()))
            .collect(),
        total: page.total,
    })
}

/// F-164: a project's versions, for the inspector's list.
///
/// Read-only, and it asks the provider rather than the resolver: "Show
/// versions" answers what exists, not what would install. `gameVersion` and
/// `loader` narrow the list when the screen already knows the target; both are
/// optional so a probe of the whole list is still possible.
#[tauri::command]
pub async fn list_project_versions(
    state: tauri::State<'_, AppState>,
    provider: String,
    project_id: String,
    game_version: Option<String>,
    loader: Option<String>,
) -> Result<Vec<ProjectVersionDto>, IpcError> {
    let client = crate::providers::build(state.inner(), &provider)?;
    versions_with(
        client.as_ref(),
        &project_id,
        game_version.as_deref(),
        loader.as_deref(),
    )
    .await
}

/// The body of `list_project_versions`: the provider is a parameter so a test
/// can point a real client at wiremock.
pub(crate) async fn versions_with(
    provider: &dyn mm_core::providers::Provider,
    project_id: &str,
    game_version: Option<&str>,
    loader: Option<&str>,
) -> Result<Vec<ProjectVersionDto>, IpcError> {
    let id = project_id.trim();
    if id.is_empty() {
        return Err(IpcError::invalid_input(
            "a project id is required to list versions",
        ));
    }
    let game = game_version.map(str::trim).filter(|v| !v.is_empty());
    let loader = loader.map(str::trim).filter(|v| !v.is_empty());
    let versions = provider
        .get_versions(id, game, loader.map(str::to_lowercase).as_deref())
        .await
        .map_err(|e| IpcError::from_provider(&e))?;
    Ok(versions.iter().map(ProjectVersionDto::from_core).collect())
}

/// Resolve-only preview: never writes, never downloads (F-063, dry-run by
/// construction). `existing_files` feeds the F-065 info warning.
#[tauri::command]
pub async fn build_install_plan(
    state: tauri::State<'_, AppState>,
    provider: String,
    projects: Vec<String>,
    game_version: String,
    loader: String,
    instance_root: Option<String>,
) -> Result<InstallPlanDto, IpcError> {
    use mm_core::resolver::resolve_and_plan;
    let client = crate::providers::build(state.inner(), &provider)?;
    if projects.is_empty() {
        return Err(IpcError::invalid_input("no projects given"));
    }
    let existing = existing_filenames(instance_root)?;
    let plan = resolve_and_plan(
        client.as_ref(),
        &projects,
        &game_version,
        &loader,
        &existing,
    )
    .await
    .map_err(|e| IpcError::from_resolve(&e))?;
    Ok(InstallPlanDto {
        entries: plan.entries.iter().map(PlanEntryDto::from_core).collect(),
        summary: PlanSummaryDto {
            selected_count: plan.summary.selected_count,
            dependency_count: plan.summary.dependency_count,
            total_count: plan.summary.total_count,
            downloadable_count: plan.summary.downloadable_count,
            blocked_count: plan.summary.blocked_count,
            game_version: plan.summary.game_version.clone(),
            loader: plan.summary.loader.clone(),
            requires_confirmation: mm_core::resolver::requires_confirmation(&plan.summary),
        },
        warnings: plan.warnings.iter().map(WarningDto::from_core).collect(),
    })
}

/// Read-only instance inventory: mods facts (with every classification axis),
/// locked entries and loaders.
#[tauri::command]
pub async fn scan_instance(
    instance_root: String,
    game_version: String,
    loader: String,
) -> Result<InstanceSnapshotDto, IpcError> {
    let root = resolve_dir(&instance_root)?;
    let target = mm_core::instances::ContentTarget {
        game_version,
        loader,
    };
    tauri::async_runtime::spawn_blocking(move || scan_instance_at(root, target))
        .await
        .map_err(IpcError::internal)?
}

/// The body of [`scan_instance`], split out so the mapping it owns — the axes
/// onto the DTO, the lock onto both halves — is testable without a webview.
pub(crate) fn scan_instance_at(
    root: PathBuf,
    target: mm_core::instances::ContentTarget,
) -> Result<InstanceSnapshotDto, IpcError> {
    use mm_core::instances::{classify_content, read_lock, scan_mods, Instance, LockFile};
    use mm_core::jar_reader::{detect_loaders, ScanCache};
    let facts = scan_mods(&Instance {
        root: root.clone(),
        minecraft_root: root.clone(),
    });
    let lock = match read_lock(&root.join(mm_core::instances::LOCK_FILE_NAME)) {
        Ok(lock) => lock,
        // A newer lock schema is a typed refusal, never an empty list
        // (§5.10) — this is the only place that surfaces it.
        Err(e @ mm_core::instances::LockError::NewerSchema { .. }) => {
            return Err(IpcError::from_lock(&e));
        }
        // Any other read failure is "nothing recorded", which is the safe
        // direction: the files simply stay external/unknown.
        Err(_) => LockFile::default(),
    };
    let content = classify_content(facts, &lock, &target);
    // Authoritative launchers are empty for now; jar scan fills it
    // (F-092/F-093 sources land with profile support in M2).
    let mut cache = ScanCache::new();
    let mods_dir = root.join("mods");
    let loaders = detect_loaders(&[], &mods_dir, &mut cache);
    let source = if loaders.is_empty() {
        "unknown"
    } else {
        "jars"
    };
    Ok(InstanceSnapshotDto {
        loaders: loaders.iter().map(|l| l.as_str().to_string()).collect(),
        loader_source: source.to_string(),
        mods: content.facts.iter().map(LocalFactDto::from_fact).collect(),
        locked: lock
            .entries
            .iter()
            .map(|e| LockEntryDto {
                provider: e.provider.clone(),
                project_id: e.project_id.clone(),
                slug: e.slug.clone(),
                version_id: e.version_id.clone(),
                filename: e.filename.clone(),
                sha1: e.sha1.clone(),
            })
            .collect(),
        content_warnings: content
            .warnings
            .iter()
            .map(ContentWarningDto::from_core)
            .collect(),
    })
}

/// F-095: the read-only validation report for one registered instance.
///
/// The row is the input, not the folder: the checks read `source`, the name
/// and the recorded target, and only the registry knows them. The id is the
/// row key, so the webview never names a folder core has not been told about.
#[tauri::command]
pub async fn validate_instance(
    state: tauri::State<'_, AppState>,
    instance_id: String,
) -> Result<ValidationReportDto, IpcError> {
    validate_instance_at(state.inner(), &instance_id).await
}

/// The body of [`validate_instance`], with the state as a parameter so the
/// bridge's own mapping — id to row, row to report — is testable.
pub(crate) async fn validate_instance_at(
    state: &AppState,
    instance_id: &str,
) -> Result<ValidationReportDto, IpcError> {
    let id = instance_id.trim().to_string();
    if id.is_empty() {
        return Err(IpcError::invalid_input("instance id is empty"));
    }
    let row = state
        .with_db(move |db| {
            mm_core::db::instances::get(db, &id)
                .map_err(|e| row_error(&e))?
                .ok_or_else(|| IpcError::new(ErrorCode::NotFound, format!("no instance {id}")))
        })
        .await?;
    // The validator stats, lists and reads the folder; it is blocking work and
    // belongs off the async worker like every other disk pass.
    tauri::async_runtime::spawn_blocking(move || {
        mm_core::instances::validation::validate_instance(&row)
    })
    .await
    .map_err(|e| IpcError::internal(format!("blocking task failed: {e}")))
    .map(ValidationReportDto::from)
}

/// Read-only update preview (F-120): no journal, no lock rewrite, no row.
///
/// The provider is built before the folder is resolved so a missing
/// CurseForge key or an unknown provider id is the answer, independent of
/// which folder the webview named.
#[tauri::command]
pub async fn check_instance_updates(
    state: tauri::State<'_, AppState>,
    req: CheckUpdatesRequest,
) -> Result<UpdatePreviewDto, IpcError> {
    let provider = crate::providers::build(state.inner(), &req.provider)?;
    check_updates_with(provider.as_ref(), req).await
}

/// The body of `check_instance_updates` with the provider as a parameter.
///
/// The seam exists for the same reason `execute_install_with` does: the
/// bridge's own job - resolving the folder and mapping `UpdateError` to the
/// typed code the UI translates - can be exercised without a network.
pub(crate) async fn check_updates_with(
    provider: &dyn mm_core::providers::Provider,
    req: CheckUpdatesRequest,
) -> Result<UpdatePreviewDto, IpcError> {
    let root = resolve_dir(&req.instance_root)?;
    mm_core::updates::check_updates(provider, &root, &req.game_version, &req.loader)
        .await
        .map(Into::into)
        .map_err(|e| match &e {
            mm_core::updates::UpdateError::NeedsConcreteTarget => {
                IpcError::invalid_input(e.to_string())
            }
            mm_core::updates::UpdateError::Provider(p) => IpcError::from_provider(p),
            mm_core::updates::UpdateError::Lock(l) => IpcError::from_lock(l),
        })
}

#[tauri::command]
pub async fn preview_toggle(req: PreviewToggleDto) -> Result<TogglePlanDto, IpcError> {
    let mods_dir = mods_dir_of(&resolve_dir(&req.instance_root)?);
    let files = relative_paths(&mods_dir, &req.files);
    tauri::async_runtime::spawn_blocking(move || {
        use mm_core::instances::toggle::preview_toggle;
        let plan = preview_toggle(&mods_dir, req.action.into(), &files);
        Ok(TogglePlanDto {
            entries: plan
                .entries
                .iter()
                .map(|e| PreviewEntryDto {
                    filename: file_name(&e.source),
                    dest_filename: file_name(&e.dest),
                    allowed: e.allowed,
                    reason: e.reason.clone(),
                })
                .collect(),
        })
    })
    .await
    .map_err(IpcError::internal)?
}

/// Rename-only mutation. The plan is **recomputed server-side** from the
/// same inputs — a plan body from the webview is never trusted.
#[tauri::command]
pub async fn execute_toggle(
    state: tauri::State<'_, AppState>,
    req: PreviewToggleDto,
) -> Result<Vec<ToggleResultDto>, IpcError> {
    let mods_dir = mods_dir_of(&resolve_dir(&req.instance_root)?);
    // F-168: a rename is the app's own write — the watcher must stay quiet.
    state.note_own_write(&mods_dir);
    let files = relative_paths(&mods_dir, &req.files);
    tauri::async_runtime::spawn_blocking(move || {
        use mm_core::instances::toggle::{execute_toggle, preview_toggle};
        let action = req.action.into();
        let plan = preview_toggle(&mods_dir, action, &files);
        let results = execute_toggle(&plan);
        Ok(results
            .iter()
            .map(|r| ToggleResultDto {
                filename: file_name(&r.source),
                dest_filename: file_name(&r.dest),
                state: format!("{:?}", r.state),
                reason: r.reason.clone(),
            })
            .collect())
    })
    .await
    .map_err(IpcError::internal)?
}

// --- Safe content removal (F-111/F-112) ---------------------------------

/// Read-only removal preview. Nothing is created or moved here; every entry
/// carries its guard verdict and whether it needs the typed word.
#[tauri::command]
pub async fn preview_remove_content(
    req: RemovePreviewRequestDto,
) -> Result<RemovePlanDto, IpcError> {
    let root = resolve_dir(&req.instance_root)?;
    let mods_dir = mods_dir_of(&root);
    tauri::async_runtime::spawn_blocking(move || {
        use mm_core::instances::remove::build_remove_preview;
        let candidates = remove_candidates(&root, &mods_dir, &req.files);
        let plan = build_remove_preview(&mods_dir, &candidates, std::time::SystemTime::now());
        Ok(RemovePlanDto {
            requires_confirmation: plan.requires_confirmation(),
            entries: plan
                .entries
                .iter()
                .map(|e| RemoveEntryDto {
                    filename: file_name(&e.source),
                    rel_path: relative_label(&mods_dir, &e.source),
                    allowed: e.allowed,
                    requires_confirmation: e.requires_confirmation,
                    reason_code: e.reason_code.to_string(),
                    reason: e.reason.clone(),
                })
                .collect(),
        })
    })
    .await
    .map_err(IpcError::internal)?
}

/// Move the selected files into the dated backup folder. The plan is rebuilt
/// here, so a file that changed since the preview is re-guarded rather than
/// trusted; external/unknown entries refuse the whole run without the word.
#[tauri::command]
pub async fn execute_remove_content(
    state: tauri::State<'_, AppState>,
    req: RemoveExecuteRequestDto,
) -> Result<RemoveRunDto, IpcError> {
    let root = resolve_dir(&req.instance_root)?;
    let mods_dir = mods_dir_of(&root);
    // F-168: the removal moves files — the app's own write, not staleness.
    state.note_own_write(&mods_dir);
    tauri::async_runtime::spawn_blocking(move || {
        use mm_core::instances::remove::{build_remove_preview, execute_remove, RemoveError};
        let candidates = remove_candidates(&root, &mods_dir, &req.files);
        let plan = build_remove_preview(&mods_dir, &candidates, std::time::SystemTime::now());
        let run = execute_remove(&plan, &req.confirmation).map_err(|e| match e {
            RemoveError::ConfirmationRequired => IpcError::invalid_input("confirmation required"),
        })?;
        Ok(RemoveRunDto {
            results: run
                .results
                .iter()
                .map(|r| RemoveResultDto {
                    filename: file_name(&r.source),
                    rel_path: relative_label(&mods_dir, &r.source),
                    state: r.state.as_str().to_string(),
                    reason_code: r.reason_code.clone(),
                    message: r.message.clone(),
                })
                .collect(),
            manifest_error: run.manifest_error,
        })
    })
    .await
    .map_err(IpcError::internal)?
}

// --- shared guards ------------------------------------------------------

/// Canonicalize a webview-supplied directory: missing or non-dir → typed
/// error. Symlinks resolve through canonicalize, so the caller gets the
/// real target.
pub(crate) fn resolve_dir(raw: &str) -> Result<PathBuf, IpcError> {
    let p = PathBuf::from(raw.trim());
    if p.as_os_str().is_empty() {
        return Err(IpcError::invalid_input("empty path"));
    }
    let canon = std::fs::canonicalize(&p)
        .map_err(|e| IpcError::io(format!("cannot open {}: {e}", p.display())))?;
    if !canon.is_dir() {
        return Err(IpcError::invalid_input("not a folder"));
    }
    Ok(canon)
}

/// `<instance>/mods`, canonical when it exists. Canonical matters because the
/// scan reports canonical paths; a non-canonical root would make every
/// `strip_prefix` fall back to a bare filename.
fn mods_dir_of(root: &Path) -> PathBuf {
    let raw = root.join("mods");
    std::fs::canonicalize(&raw).unwrap_or(raw)
}

/// Turn webview-supplied relative paths into paths inside `mods_dir`.
///
/// The DTO documents these as paths inside the folder, and that is the only
/// shape that can work: `preview_one` needs a real existing file that
/// canonicalizes inside `mods_dir`, and it rejects absolute paths. The checks
/// stay on the **raw** string, because `file_name()` alone would hide
/// `../escape.jar`. Core re-checks containment afterwards, so this is the
/// first of two gates, not the only one.
///
/// Accepted: one component (`a.jar`), or `disabled_mods/<file>` because that
/// is the only subfolder the scan returns. Everything else is dropped: `..`,
/// absolute paths, drive letters, empty components, unknown subfolders.
/// A dropped path is never re-interpreted against the process cwd.
fn relative_paths(mods_dir: &Path, raw: &[String]) -> Vec<PathBuf> {
    raw.iter()
        .filter_map(|s| {
            let trimmed = s.trim();
            if trimmed.is_empty() || trimmed.contains('\0') || trimmed.contains(':') {
                return None;
            }
            let parts: Vec<&str> = trimmed.split(['/', '\\']).collect();
            match parts.as_slice() {
                [name] if sane_component(name) => Some(mods_dir.join(name)),
                [dir, name]
                    if dir.eq_ignore_ascii_case("disabled_mods") && sane_component(name) =>
                {
                    Some(mods_dir.join(dir).join(name))
                }
                _ => None,
            }
        })
        .collect()
}

fn sane_component(part: &str) -> bool {
    !part.is_empty() && part != "." && part != ".."
}

/// `/`-separated path relative to `mods`, safe to echo back to the UI.
fn relative_label(mods_dir: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(mods_dir).unwrap_or(path);
    relative
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Candidates for a remove plan: a file with no lock record is external or
/// unknown, which is the only thing that makes the typed word mandatory.
/// An unreadable lock is treated as empty — the safe direction.
///
/// The name join is core's [`mm_core::instances::lock_entry_for_name`], the
/// same rule the scan uses to attach identity: the lock records the name a
/// file had before a disable rename, so an exact match alone would mark every
/// disabled file as external and demand the typed word for content this app
/// installed itself.
fn remove_candidates(root: &Path, mods_dir: &Path, raw: &[String]) -> Vec<RemoveCandidate> {
    use mm_core::instances::lock_entry_for_name;
    let locked = mm_core::instances::read_lock(&root.join("instance.lock.json"))
        .map(|l| l.entries)
        .unwrap_or_default();
    relative_paths(mods_dir, raw)
        .into_iter()
        .map(|path| {
            let external = {
                let disk = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default();
                lock_entry_for_name(&locked, disk).is_none()
            };
            RemoveCandidate { path, external }
        })
        .collect()
}

fn file_name(p: &std::path::Path) -> String {
    p.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string()
}

/// Filenames already present in the instance mods dir (F-065 info warning).
fn existing_filenames(instance_root: Option<String>) -> Result<HashSet<String>, IpcError> {
    let root = match instance_root {
        Some(r) => r.trim().to_string(),
        None => return Ok(HashSet::new()),
    };
    // A folder that is not there holds no installed mods. That is an answer,
    // not a failure: `execute_install` decides separately whether the instance
    // itself must exist, and a preview of a fresh folder should say "nothing
    // installed yet" rather than refuse to look.
    let Ok(canon) = std::fs::canonicalize(&root) else {
        return Ok(HashSet::new());
    };
    let mut out = HashSet::new();
    if let Ok(rd) = std::fs::read_dir(canon.join("mods")) {
        for e in rd.flatten() {
            if let Some(n) = e.file_name().to_str() {
                out.insert(n.to_string());
            }
        }
    }
    Ok(out)
}

#[tauri::command]
pub async fn list_instances(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<InstanceSummaryDto>, IpcError> {
    let rows = state
        .with_db(|db| mm_core::db::instances::list(db).map_err(|e| row_error(&e)))
        .await
        // Never `unwrap` into an empty list: a failure the screen cannot see is
        // worse than an error (spec §5.10).
        ?;
    Ok(rows.iter().map(summary).collect())
}

#[tauri::command]
pub async fn plan_create_instance(
    req: CreateInstanceRequest,
) -> Result<CreateInstancePlanDto, IpcError> {
    let plan = mm_core::instances::registry::plan_create(
        &PathBuf::from(req.root),
        &req.name,
        req.minecraft_version,
        req.loader,
        epoch_now(),
    )
    .map_err(|e| registry_error(&e))?;
    Ok(CreateInstancePlanDto {
        root: plan.root.to_string_lossy().into_owned(),
        name: plan.name.clone(),
        directories: plan
            .dirs
            .iter()
            .map(|d| d.to_string_lossy().into_owned())
            .collect(),
        relative_directories: plan
            .relative_dirs()
            .into_iter()
            .map(str::to_string)
            .collect(),
    })
}

#[tauri::command]
pub async fn execute_create_instance(
    state: tauri::State<'_, AppState>,
    req: CreateInstanceRequest,
) -> Result<InstanceSummaryDto, IpcError> {
    // The plan is rebuilt here, never read back from the webview: a folder
    // taken between preview and confirm makes `plan_create` refuse, and that
    // refusal is the drift detection.
    let plan = mm_core::instances::registry::plan_create(
        &PathBuf::from(req.root),
        &req.name,
        req.minecraft_version,
        req.loader,
        epoch_now(),
    )
    .map_err(|e| registry_error(&e))?;

    let row = state
        .with_db_and_journal(move |db, journal| {
            mm_core::instances::registry::execute_create(db, journal, &plan)
                .map_err(|e| registry_error(&e))
        })
        .await?;
    Ok(summary(&row))
}

#[tauri::command]
pub async fn link_instance(
    state: tauri::State<'_, AppState>,
    req: LinkInstanceRequest,
) -> Result<InstanceSummaryDto, IpcError> {
    let root = PathBuf::from(req.root);
    let name = req.name;
    let row = state
        .with_db(move |db| {
            mm_core::instances::registry::link_instance(db, &root, &name, epoch_now())
                .map_err(|e| registry_error(&e))
        })
        .await?;
    Ok(summary(&row))
}

#[tauri::command]
pub async fn list_pending_creates(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<CreateRecoveryDto>, IpcError> {
    use mm_core::instances::recovery;
    let rows = state
        .with_db_and_journal(|db, journal| Ok(recovery::pending_creates(db, journal)))
        .await?;
    Ok(rows
        .into_iter()
        .map(|c| CreateRecoveryDto {
            operation_id: c.operation_id,
            root: c.root.to_string_lossy().into_owned(),
            instance_id: c.instance_id,
            action: c.action.key().to_string(),
            reason: c.reason.key().to_string(),
        })
        .collect())
}

/// Finishes a crashed create. Takes an operation id only — the root comes from
/// the record, so the webview never names a folder for core to act on.
#[tauri::command]
pub async fn finish_create(
    state: tauri::State<'_, AppState>,
    operation_id: String,
) -> Result<InstanceSummaryDto, IpcError> {
    use mm_core::instances::recovery;
    let row = state
        .with_db_and_journal(move |db, journal| {
            recovery::finish(db, journal, &operation_id).map_err(|e| registry_error(&e))
        })
        .await?;
    Ok(summary(&row))
}

/// Abandons a crashed create: removes the standard folders that are still
/// empty, keeps the root, and closes the record. Returns how many went.
#[tauri::command]
pub async fn abandon_create(
    state: tauri::State<'_, AppState>,
    operation_id: String,
) -> Result<usize, IpcError> {
    use mm_core::instances::recovery;
    state
        .with_db_and_journal(move |_db, journal| {
            recovery::abandon(journal, &operation_id).map_err(|e| registry_error(&e))
        })
        .await
}

/// Opens an instance folder in the system file manager.
///
/// Deliberately not a plugin command. `opener`'s `open_path` is scope-gated,
/// and the only scope that can cover an instance root is `**` — every path on
/// the machine — which would be the opposite of the webview-is-untrusted rule
/// AGENTS.md §5.2 exists to enforce. The plugin's own `Opener` methods do not
/// consult the scope, so the check lives here: the folder must be one this app
/// registered. A refused path is our refusal, not a silent no-op.
#[tauri::command]
pub async fn open_instance_folder(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    root: String,
) -> Result<(), IpcError> {
    let requested = PathBuf::from(&root);
    // The registry is consulted before the path is touched, so a registered
    // instance whose folder was deleted says so instead of surfacing a raw
    // NotFound from the operating system. `find_by_path` also queries one row:
    // `list` would decode every row's `source`, letting one corrupt value
    // anywhere in the table fail this command.
    let canonical = state
        .with_db(move |db| {
            if mm_core::db::instances::find_by_path(db, &requested)
                .map_err(|e| row_error(&e))?
                .is_none()
            {
                return Err(IpcError::invalid_input(
                    "that folder is not a registered instance",
                ));
            }
            std::fs::canonicalize(&requested).map_err(|e| {
                IpcError::new(
                    ErrorCode::NotFound,
                    format!("instance folder is missing: {e}"),
                )
            })
        })
        .await?;

    tauri::async_runtime::spawn_blocking(move || {
        app.opener()
            .open_path(canonical.to_string_lossy().into_owned(), None::<&str>)
    })
    .await
    .map_err(|e| IpcError::internal(e.to_string()))?
    .map_err(IpcError::io)
}

/// F-165: opens a project's web page in the system browser — the old app's
/// `QDesktopServices.openUrl` on its URL column.
///
/// Deliberately a command, not a plugin call from the webview: the URL is
/// untrusted input (§5.2), so only the two catalogues' own pages pass, https
/// only. A refused URL is our refusal, not a silent no-op; an opener failure
/// is the typed `io` error.
#[tauri::command]
pub async fn open_project_url(app: tauri::AppHandle, url: String) -> Result<(), IpcError> {
    let checked = project_page_url(&url)?;
    tauri::async_runtime::spawn_blocking(move || app.opener().open_url(checked, None::<&str>))
        .await
        .map_err(|e| IpcError::internal(e.to_string()))?
        .map_err(IpcError::io)
}

/// The URL check for [`open_project_url`]: https, and a host of one of the
/// two catalogues (a subdomain of one counts; `www.` is one). Pure, so the
/// rule is testable without opening a browser.
pub(crate) fn project_page_url(raw: &str) -> Result<String, IpcError> {
    let parsed = tauri::Url::parse(raw)
        .map_err(|_| IpcError::invalid_input("the project page is not a valid URL"))?;
    if parsed.scheme() != "https" {
        return Err(IpcError::invalid_input(
            "the project page must be an https URL",
        ));
    }
    let host = parsed.host_str().unwrap_or("");
    let known = host == "modrinth.com"
        || host == "curseforge.com"
        || host.ends_with(".modrinth.com")
        || host.ends_with(".curseforge.com");
    if !known {
        return Err(IpcError::invalid_input(
            "the project page is not a catalogue host",
        ));
    }
    Ok(parsed.into())
}

/// F-015: when CurseForge answers `downloadUrl: null` (the mod forbids
/// distribution), the blocked plan entry still has a file page. The webview
/// never names a URL — it sends the parts, and this builds
/// `https://www.curseforge.com/minecraft/mc-mods/{slug}/files/{file_id}`,
/// the same shape [`crate::providers`] already builds for `web_url`.
///
/// The allowlist is the shape, not a parsed string: the provider must be
/// CurseForge, the slug only `a-z0-9_-` (no `/`, `\`, `..`, no uppercase),
/// the file id only digits. Pure, so the rule is testable without opening a
/// browser.
pub(crate) fn curseforge_file_page_url(
    provider: &str,
    slug: &str,
    file_id: &str,
) -> Result<String, IpcError> {
    if provider != mm_core::providers::curseforge::PROVIDER_ID {
        return Err(IpcError::invalid_input(
            "a file page exists only on CurseForge",
        ));
    }
    let slug = slug.trim();
    let is_slug = !slug.is_empty()
        && slug.len() <= 100
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if !is_slug {
        return Err(IpcError::invalid_input(
            "the file page's slug must be lowercase letters, digits, '-' or '_'",
        ));
    }
    let file_id = file_id.trim();
    let is_file_id =
        !file_id.is_empty() && file_id.len() <= 20 && file_id.bytes().all(|b| b.is_ascii_digit());
    if !is_file_id {
        return Err(IpcError::invalid_input(
            "the file page's file id must be its numeric CurseForge file id",
        ));
    }
    Ok(format!(
        "https://www.curseforge.com/minecraft/mc-mods/{slug}/files/{file_id}"
    ))
}

/// F-015: opens a CurseForge file's own page in the system browser, so a
/// blocked entry (`downloadUrl: null`) still reaches its download. Same
/// contract as [`open_project_url`]: a refusal is our refusal, an opener
/// failure is the typed `io` error.
#[tauri::command]
pub async fn open_file_page(
    app: tauri::AppHandle,
    provider: String,
    slug: String,
    file_id: String,
) -> Result<(), IpcError> {
    let checked = curseforge_file_page_url(&provider, &slug, &file_id)?;
    tauri::async_runtime::spawn_blocking(move || app.opener().open_url(checked, None::<&str>))
        .await
        .map_err(|e| IpcError::internal(e.to_string()))?
        .map_err(IpcError::io)
}

/// F-063: runs a resolved install plan, streaming progress on a channel.
///
/// The channel is the point. `download()` fires for every chunk; this is the
/// layer AGENTS.md §5.7 makes responsible, and `ProgressThrottle` is the only
/// place in the app that decides how often.
///
/// The plan is rebuilt here from the request, never read back from the
/// webview — the same rule `execute_create_instance` follows.
#[tauri::command]
pub async fn execute_install(
    state: tauri::State<'_, AppState>,
    req: InstallRequest,
    on_event: tauri::ipc::Channel<crate::dto::InstallEventDto>,
) -> Result<InstallResultDto, IpcError> {
    let provider = crate::providers::build(state.inner(), &req.provider)?;
    // Production is https-only. The flag is a parameter only so a test can
    // serve wiremock on loopback, which is what the downloader's own tests
    // do; nothing in the app ever sets it true.
    execute_install_with(state.inner(), provider.as_ref(), req, on_event, false).await
}

/// F-036: asks the install currently running to stop.
///
/// `true` when one was registered. The answer is data, not an error: asking
/// with nothing running is a normal race between the click and the batch's
/// own end, and there is nothing for the UI to show for it.
///
/// The cancelled batch reports itself through the channel
/// (`install.phase.cancelled`) and the promise (`error.cancelled`); this
/// command only plants the flag the batch checks.
#[tauri::command]
pub fn cancel_active_install(state: tauri::State<'_, AppState>) -> Result<bool, IpcError> {
    Ok(state.cancel_active_install())
}

/// The body of `execute_install`, with the provider and the state as parameters.
///
/// The seam exists so the whole command - resolve, journal, download, hash,
/// atomic rename, and every `Channel` event - can run against a wiremock
/// server in a test. Without it the command could only be exercised against
/// the real Modrinth API, which is what `verify-real-download` in CI does and
/// is not a test. Production behaviour is unchanged: the command above still
/// builds exactly one `ModrinthClient::new()`.
pub async fn execute_install_with(
    state: &AppState,
    provider: &dyn mm_core::providers::Provider,
    req: InstallRequest,
    on_event: tauri::ipc::Channel<crate::dto::InstallEventDto>,
    allow_insecure_loopback: bool,
) -> Result<InstallResultDto, IpcError> {
    use mm_core::downloader::{BatchItem, Downloader};
    use mm_core::resolver::resolve_and_plan;

    // F-036: the flag is registered BEFORE anything else — including the
    // resolve phase — so a cancel that lands while the network calls are in
    // flight is observed the moment they return. A flag registered after the
    // resolve would stop nothing: the cancel would come and go before
    // anything polls it. A second install while one runs is refused, never
    // merged into the running slot.
    let cancel = state
        .begin_install()
        .map_err(|e| IpcError::new(ErrorCode::Busy, e))?;
    // Every exit below drops the registration by construction: the resolve
    // phase can fail through plain `?` long before the batch starts, and a
    // guard makes each of those returns clean up anyway.
    let _guard = crate::state::InstallGuard::new(state, cancel.clone());

    if req.projects.is_empty() {
        return Err(IpcError::invalid_input("no projects given"));
    }
    let root = PathBuf::from(&req.instance_root);
    if !root.is_absolute() {
        // Same rule as `plan_create`: a relative root resolves against the
        // process working directory, not a folder the user chose.
        return Err(IpcError::invalid_input(
            "the instance root must be an absolute path",
        ));
    }
    // F-168: from here on the batch writes into the instance. The watcher's
    // suppression window starts now; it is refreshed when the batch settles,
    // so the trailing writes are quiet too.
    state.note_own_write(&root);

    // An install must be recordable. Checking the registry before the network
    // turns a folder that could never be recorded into one clear refusal;
    // downloading first and failing afterwards would land files nobody owns.
    let registered = {
        let root = root.clone();
        state
            .with_db(move |db| {
                mm_core::db::instances::find_by_path(db, &root)
                    .map(|row| row.is_some())
                    .map_err(|e| IpcError::internal(e.to_string()))
            })
            .await?
    };
    if !registered {
        return Err(IpcError::invalid_input(
            "the instance folder is not registered; create the instance first",
        ));
    }

    let plan = resolve_and_plan(
        provider,
        &req.projects,
        &req.game_version,
        &req.loader,
        &existing_filenames(Some(req.instance_root.clone()))?,
    )
    .await
    .map_err(|e| IpcError::from_resolve(&e))?;

    // F-036: the resolve phase cannot poll the flag itself, so the flip is
    // observed the moment the network calls return — a cancel during resolve
    // stops here instead of starting a batch nobody asked for.
    if cancel.load(Ordering::Relaxed) {
        return Err(IpcError::new(
            ErrorCode::Cancelled,
            "cancelled during the resolve phase",
        ));
    }

    // Entries carry the identity; `versions` carries the file. An entry with no
    // downloadable file is skipped rather than guessed at.
    let mut items: Vec<BatchItem> = Vec::new();
    // The history row needs the identity the plan resolved, not just the file:
    // by the time an outcome arrives the only thing the downloader still has
    // is the item id.
    let mut seeds: std::collections::HashMap<String, HistorySeed> =
        std::collections::HashMap::new();
    for entry in &plan.entries {
        if entry.status != "downloadable" {
            continue;
        }
        let Some(version_id) = entry.version_id.as_deref() else {
            continue;
        };
        let Some(version) = plan.versions.get(version_id) else {
            continue;
        };
        let Some(file) = version.files.iter().find(|f| f.primary) else {
            continue;
        };
        seeds.insert(
            version_id.to_string(),
            HistorySeed {
                provider: entry.provider.clone(),
                project_id: entry.project_id.clone(),
                slug: entry.slug.clone(),
                title: entry.title.clone(),
                version_number: entry.version_number.clone(),
                file_name: file.filename.clone(),
                file_sha1: file.sha1.clone(),
            },
        );
        items.push(BatchItem {
            item_id: version_id.to_string(),
            project_id: entry.project_id.clone(),
            title: entry.title.clone(),
            filename: file.filename.clone(),
            url: file.url.clone(),
            size: Some(file.size),
            sha1_hex: file.sha1.clone(),
            sha512_hex: file.sha512.clone(),
            // The provider's own declaration, straight from the version record
            // that resolved this entry. Not the jar's: reading the archive here
            // would be a second parse of bytes the resolver never opened, and
            // the jar may only carry a range (F-097).
            game_versions: version.game_versions.clone(),
            allow_insecure_loopback,
        });
    }
    if items.is_empty() {
        return Err(IpcError::invalid_input("nothing to install"));
    }

    let target = root.join("mods");
    // An install targets an instance that already exists. `create_dir_all`
    // below would happily create the root as a side effect, leaving a folder
    // no row claims and no recovery knows about — the same unregistered
    // directory `execute_create_instance` exists to prevent.
    if !root.is_dir() {
        return Err(IpcError::invalid_input(
            "the instance folder does not exist",
        ));
    }
    std::fs::create_dir_all(&target).map_err(IpcError::io)?;
    let downloader = Downloader::new(3).map_err(|e| IpcError::internal(e.to_string()))?;
    // F-036: the flag was registered at the top of this function, before the
    // resolve phase, so `cancel_active_install` can flip it from the very
    // first network call on. The `_guard` above drops it on every exit; this
    // explicit end narrows the window to the batch's own tail.
    let journal = state.journal_handle();
    let mut throttle = crate::progress::ProgressThrottle::new();
    let mut installed: Vec<String> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    // Every terminal event, in the order the downloader produced it. A
    // throttled non-terminal event never gets here; a terminal one always
    // does, which is what makes this the log's source.
    let mut outcomes: Vec<(String, ItemProgress)> = Vec::new();
    let mut operation_id = String::new();

    {
        // Lock, write, drop. Never held across the download, which is the whole
        // reason `execute_batch` takes a callback and not a `&Journal`.
        let mut write = |op: JournalOp| -> Result<OperationRecord, JournalError> {
            let g = journal
                .lock()
                .map_err(|_| JournalError::ItemMissing("journal lock poisoned".into()))?;
            match op {
                JournalOp::Start { target: t, items } => {
                    let r = g.start(OperationKind::DownloadBatch, "", &t, items)?;
                    operation_id = r.operation_id.clone();
                    Ok(r)
                }
                JournalOp::Operation(state) => g.transition_operation(&operation_id, state, None),
                JournalOp::Item { item_id, state } => {
                    g.transition_item(&operation_id, &item_id, state, None)
                }
                JournalOp::Items { transitions } => {
                    g.transition_items(&operation_id, &transitions, None)
                }
                // A download batch is not a pack apply: the two never share a
                // record, and this writer has no pack to start one with.
                JournalOp::PackStart { .. } => Err(JournalError::ItemMissing(
                    "a download batch cannot start a pack apply".into(),
                )),
            }
        };
        let mut emit = |item_id: &str, p: ItemProgress| {
            let terminal = !matches!(p, ItemProgress::Started { .. } | ItemProgress::Verifying);
            if !throttle.allows(terminal, std::time::Instant::now()) {
                return;
            }
            match &p {
                ItemProgress::Landed { path } => {
                    installed.push(path.to_string_lossy().into_owned())
                }
                ItemProgress::Skipped { path } => skipped.push(path.to_string_lossy().into_owned()),
                _ => {}
            }
            if terminal {
                outcomes.push((item_id.to_string(), p.clone()));
            }
            let dto = crate::progress::to_dto(item_id, &p);
            // A closed channel means the window went away. The download keeps
            // running and the journal keeps the record, so there is nothing the
            // caller could do about it — not an error worth failing the install.
            let _ = on_event.send(dto);
        };
        // F-020: the batch's own bar, beside the per-item stream. Its own
        // throttle, because the two streams must not starve each other: the
        // terminal batch event is explicit now (F-020's `terminal` field),
        // and it is never held back — a swallowed final event would leave the
        // bar short of where the batch ended, or frozen on a cancel.
        let mut batch_throttle = crate::progress::ProgressThrottle::new();
        let mut batch_emit = |p: mm_core::downloader::BatchProgress| {
            if !batch_throttle.allows(p.terminal, std::time::Instant::now()) {
                return;
            }
            let _ = on_event.send(crate::progress::batch_to_dto(&p));
        };
        let batch = mm_core::downloader::execute_batch(
            &downloader,
            &mut write,
            &target,
            &items,
            cancel.clone(),
            &mut emit,
            &mut batch_emit,
        )
        .await;
        state.end_install(&cancel);

        // The log is written even when the batch stopped early: a failure is
        // the row a user is most likely to look for. If the write itself fails
        // the batch's own error wins — a history row is worth less than the
        // file that did not land, and the journal still holds the batch.
        let history = log_history(state, &seeds, &outcomes, &req.game_version, &req.loader).await;
        match batch {
            Ok(_) => history?,
            Err(e) => {
                drop(history);
                return Err(install_batch_error(&e));
            }
        }
    }

    // The journal narrates an unfinished batch; the lock and the table are the
    // record of what the batch installed. Only a fully successful batch gets
    // here, so every item is a file that landed (a skipped item already held
    // the right bytes and is just as installed).
    //
    // shortcut: a batch that fails halfway leaves its landed items out of the
    // lock. The journal still names them; recording the partial set belongs to
    // the batch-recovery slice, where the resume consumer will live.
    let record_root = root.clone();
    let records: Vec<mm_core::instances::InstalledRecord> = items
        .iter()
        .map(|item| mm_core::instances::InstalledRecord {
            provider: provider.provider_id().to_string(),
            project_id: item.project_id.clone(),
            version_id: item.item_id.clone(),
            file_name: item.filename.clone(),
            sha1: item.sha1_hex.clone().unwrap_or_default(),
            sha512: item.sha512_hex.clone().unwrap_or_default(),
            game_versions: item.game_versions.clone(),
        })
        .collect();
    // F-168: the batch has settled — refresh the suppression so the writes
    // still landing do not mark the content stale, then read the record back.
    state.note_own_write(&root);
    state
        .with_db(move |db| {
            mm_core::instances::record_install(db, &record_root, &records).map_err(|e| {
                IpcError::internal(format!(
                    "the files were installed but could not be recorded: {e}"
                ))
            })
        })
        .await?;

    Ok(InstallResultDto {
        operation_id,
        installed,
        skipped,
    })
}

/// One `BatchError` in one place, so plan and execute cannot disagree (F-036).
///
/// `Cancelled` is the user's own terminal state, not a failing disk: it gets
/// its own code and the UI translates it as such. Journal and download
/// failures stay `io`, which is what they are.
fn install_batch_error(e: &mm_core::downloader::BatchError) -> IpcError {
    match e {
        mm_core::downloader::BatchError::Cancelled => IpcError::new(ErrorCode::Cancelled, e),
        mm_core::downloader::BatchError::Journal(_)
        | mm_core::downloader::BatchError::Download { .. } => IpcError::io(e.to_string()),
    }
}

/// What a history row needs that only the resolved plan knows.
///
/// Keyed by item id, because that is all the downloader still carries when an
/// outcome arrives.
struct HistorySeed {
    provider: String,
    project_id: String,
    slug: String,
    title: String,
    version_number: Option<String>,
    file_name: String,
    file_sha1: Option<String>,
}

/// How much of a failure message one row keeps.
///
/// A downloader error can carry a server's whole answer; a log row is a line,
/// not a transcript. The cut is on characters, never bytes, so it cannot split
/// a multi-byte character in half.
const HISTORY_MESSAGE_LIMIT: usize = 500;

/// Turn the batch's terminal events into rows, in the order they happened.
///
/// A pure function on purpose: the interesting part — which outcome becomes
/// which status, and what a row keeps — is testable without a database, a
/// server or a channel.
fn history_rows(
    seeds: &std::collections::HashMap<String, HistorySeed>,
    outcomes: &[(String, ItemProgress)],
    game_version: &str,
    loader: &str,
    created_at: i64,
) -> Vec<mm_core::db::download_history::NewDownload> {
    use mm_core::db::download_history::{NewDownload, Status};

    let mut rows = Vec::with_capacity(outcomes.len());
    for (item_id, progress) in outcomes {
        // An outcome whose identity the plan does not know is not a row we can
        // write: the history screen would show a project with no name.
        let Some(seed) = seeds.get(item_id) else {
            continue;
        };
        let (status, destination, message) = match progress {
            ItemProgress::Landed { path } => (
                Status::Success,
                Some(path.to_string_lossy().into_owned()),
                String::new(),
            ),
            ItemProgress::Skipped { path } => (
                Status::Skipped,
                Some(path.to_string_lossy().into_owned()),
                String::new(),
            ),
            ItemProgress::Failed { message } => (
                Status::Failed,
                None,
                message.chars().take(HISTORY_MESSAGE_LIMIT).collect(),
            ),
            ItemProgress::Cancelled => (Status::Cancelled, None, String::new()),
            // Not terminal, so `emit` never collects them.
            ItemProgress::Started { .. } | ItemProgress::Verifying => continue,
        };
        rows.push(NewDownload {
            provider: seed.provider.clone(),
            project_id: seed.project_id.clone(),
            slug: seed.slug.clone(),
            title: seed.title.clone(),
            version_id: Some(item_id.clone()),
            version_number: seed.version_number.clone(),
            game_version: game_version.to_string(),
            loader: loader.to_string(),
            file_name: seed.file_name.clone(),
            file_sha1: seed.file_sha1.clone(),
            destination_path: destination,
            status,
            message,
            created_at,
        });
    }
    rows
}

/// F-137: the three history paths run through one mapper.
///
/// The log write, the log read and the clear all touch the same database, so
/// a held writer has one answer: `DatabaseBusy` (`db_error`), not `internal`
/// with the raw `database is locked` text underneath it. One seam, because
/// three hand-written `map_err` calls are three chances to forget this.
async fn history<T, F>(state: &AppState, f: F) -> Result<T, IpcError>
where
    T: Send + 'static,
    F: FnOnce(&Db) -> Result<T, mm_core::db::DbError> + Send + 'static,
{
    state.with_db(|db| f(db).map_err(|e| db_error(&e))).await
}

/// Write the rows `history_rows` built, if there are any.
///
/// One `with_db` for the whole batch: the lock is taken once, and a batch of
/// twenty items does not queue twenty database turns behind the UI's reads.
async fn log_history(
    state: &AppState,
    seeds: &std::collections::HashMap<String, HistorySeed>,
    outcomes: &[(String, ItemProgress)],
    game_version: &str,
    loader: &str,
) -> Result<(), IpcError> {
    let rows = history_rows(seeds, outcomes, game_version, loader, epoch_now());
    if rows.is_empty() {
        return Ok(());
    }
    history(state, move |db| {
        for row in &rows {
            mm_core::db::download_history::log(db, row)?;
        }
        Ok(())
    })
    .await
}

/// F-152/F-153: the install log, newest first.
///
/// `status` is the tab: absent means every outcome. An unknown value is
/// refused rather than silently ignored — a filter that matches nothing
/// because it was misspelled is worse than one that says so.
#[tauri::command]
pub async fn list_download_history(
    state: tauri::State<'_, AppState>,
    query: DownloadHistoryQueryDto,
) -> Result<Vec<DownloadHistoryEntryDto>, IpcError> {
    list_history_at(state.inner(), query).await
}

/// The read body of [`list_download_history`], against a state a test owns.
async fn list_history_at(
    state: &AppState,
    query: DownloadHistoryQueryDto,
) -> Result<Vec<DownloadHistoryEntryDto>, IpcError> {
    let status = match query.status.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(value) => Some(
            mm_core::db::download_history::Status::parse(value)
                .ok_or_else(|| IpcError::invalid_input(format!("unknown status: {value}")))?,
        ),
    };
    let core = mm_core::db::download_history::Query {
        status,
        search: query.search,
        limit: query.limit,
    };
    history(state, move |db| {
        mm_core::db::download_history::list(db, &core)
    })
    .await
    .map(|rows| rows.iter().map(DownloadHistoryEntryDto::from).collect())
}

/// Deletes every history row and answers how many went.
///
/// The count is what the screen shows before returning to the empty state; a
/// bare `()` would leave the UI guessing whether anything happened.
#[tauri::command]
pub async fn clear_download_history(state: tauri::State<'_, AppState>) -> Result<u32, IpcError> {
    clear_history_at(state.inner()).await
}

/// The write body of [`clear_download_history`], against a state a test owns.
async fn clear_history_at(state: &AppState) -> Result<u32, IpcError> {
    history(state, mm_core::db::download_history::clear)
        .await
        .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
}

/// Where the live CurseForge key comes from, and where its file lives — never
/// the key itself (ADR 0004 §2-1-4/§2-1-5).
#[tauri::command]
pub fn curseforge_key_status(
    state: tauri::State<'_, AppState>,
) -> Result<CurseForgeKeyDto, IpcError> {
    crate::providers::key_status(state.inner())
}

/// Writes the CurseForge key the user just typed. The value goes in; the
/// answer is the status DTO, never the key back.
#[tauri::command]
pub fn save_curseforge_key(
    state: tauri::State<'_, AppState>,
    key: String,
) -> Result<CurseForgeKeyDto, IpcError> {
    crate::providers::save_key(state.inner(), &key)
}

#[cfg(test)]
pub(crate) mod backup_tests;
#[cfg(test)]
pub(crate) mod channel_tests;
#[cfg(test)]
pub(crate) mod diagnostics_tests;
#[cfg(test)]
pub(crate) mod export_tests;
#[cfg(test)]
pub(crate) mod history_tests;
#[cfg(test)]
pub(crate) mod install_tests;
#[cfg(test)]
pub(crate) mod legacy_tests;
#[cfg(test)]
pub(crate) mod operations_tests;
#[cfg(test)]
pub(crate) mod pack_tests;
#[cfg(test)]
pub(crate) mod target_tests;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
pub(crate) mod updates_tests;
#[cfg(test)]
pub(crate) mod validation_tests;
