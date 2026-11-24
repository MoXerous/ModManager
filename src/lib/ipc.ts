import { Channel, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

import type { AppInfo } from '../bindings/AppInfo';
import type { AppPathsDto } from '../bindings/AppPathsDto';
import type { BackupEventDto } from '../bindings/BackupEventDto';
import type { BackupListDto } from '../bindings/BackupListDto';
import type { BackupRequest } from '../bindings/BackupRequest';
import type { BackupResultDto } from '../bindings/BackupResultDto';
import type { CheckUpdatesRequest } from '../bindings/CheckUpdatesRequest';
import type { ContentStaleDto } from '../bindings/ContentStaleDto';
import type { CreateInstancePlanDto } from '../bindings/CreateInstancePlanDto';
import type { CreateRecoveryDto } from '../bindings/CreateRecoveryDto';
import type { DownloadHistoryEntryDto } from '../bindings/DownloadHistoryEntryDto';
import type { ExportArchiveImportRequest } from '../bindings/ExportArchiveImportRequest';
import type { ExportArchivePreviewDto } from '../bindings/ExportArchivePreviewDto';
import type { ExportArchivePreviewRequest } from '../bindings/ExportArchivePreviewRequest';
import type { InstallEventDto } from '../bindings/InstallEventDto';
import type { InstallRequest } from '../bindings/InstallRequest';
import type { InstallResultDto } from '../bindings/InstallResultDto';
import type { CreateInstanceRequest } from '../bindings/CreateInstanceRequest';
import type { CurseForgeKeyDto } from '../bindings/CurseForgeKeyDto';
import type { IpcError } from '../bindings/IpcError';
import type { InstanceSnapshotDto } from '../bindings/InstanceSnapshotDto';
import type { InstanceSummaryDto } from '../bindings/InstanceSummaryDto';
import type { InstallPlanDto } from '../bindings/InstallPlanDto';
import type { LegacyImportPlanDto } from '../bindings/LegacyImportPlanDto';
import type { LegacyImportReportDto } from '../bindings/LegacyImportReportDto';
import type { LegacyScanDto } from '../bindings/LegacyScanDto';
import type { LinkInstanceRequest } from '../bindings/LinkInstanceRequest';
import type { ModpackApplyResultDto } from '../bindings/ModpackApplyResultDto';
import type { ModpackExportPlanDto } from '../bindings/ModpackExportPlanDto';
import type { ModpackExportRequest } from '../bindings/ModpackExportRequest';
import type { ModpackExportSummaryDto } from '../bindings/ModpackExportSummaryDto';
import type { ModpackExportWriteRequest } from '../bindings/ModpackExportWriteRequest';
import type { ModpackInstallRequest } from '../bindings/ModpackInstallRequest';
import type { MetadataDto } from '../bindings/MetadataDto';
import type { ModpackPlanDto } from '../bindings/ModpackPlanDto';
import type { OperationAssessmentDto } from '../bindings/OperationAssessmentDto';
import type { OperationsListingDto } from '../bindings/OperationsListingDto';
import type { PackEventDto } from '../bindings/PackEventDto';
import type { PackRecoveryDto } from '../bindings/PackRecoveryDto';
import type { PackRecoveryResultDto } from '../bindings/PackRecoveryResultDto';
import type { PendingRestoreDto } from '../bindings/PendingRestoreDto';
import type { ProjectVersionDto } from '../bindings/ProjectVersionDto';
import type { RemovePlanDto } from '../bindings/RemovePlanDto';
import type { RemoveRunDto } from '../bindings/RemoveRunDto';
import type { RestoreEventDto } from '../bindings/RestoreEventDto';
import type { RestoreExecuteRequest } from '../bindings/RestoreExecuteRequest';
import type { RestorePlanDto } from '../bindings/RestorePlanDto';
import type { RestorePreviewRequest } from '../bindings/RestorePreviewRequest';
import type { RestoreRunDto } from '../bindings/RestoreRunDto';
import type { SearchPageDto } from '../bindings/SearchPageDto';
import type { TogglePlanDto } from '../bindings/TogglePlanDto';
import type { ToggleResultDto } from '../bindings/ToggleResultDto';
import type { ApplyUpdateRequest } from '../bindings/ApplyUpdateRequest';
import type { UpdateDownloadResultDto } from '../bindings/UpdateDownloadResultDto';
import type { UpdateInstallPlanDto } from '../bindings/UpdateInstallPlanDto';
import type { UpdateInstallPlanRequest } from '../bindings/UpdateInstallPlanRequest';
import type { UpdateInstallResultDto } from '../bindings/UpdateInstallResultDto';
import type { UpdatePreviewDto } from '../bindings/UpdatePreviewDto';
import type { TargetPlanDto } from '../bindings/TargetPlanDto';
import type { TargetPlanRequest } from '../bindings/TargetPlanRequest';
import type { PrunePlanDto } from '../bindings/PrunePlanDto';
import type { PrunePlanRequest } from '../bindings/PrunePlanRequest';
import type { ExecutePruneRequest } from '../bindings/ExecutePruneRequest';
import type { PruneReportDto } from '../bindings/PruneReportDto';
import type { WorldsPreviewDto } from '../bindings/WorldsPreviewDto';
import type { ValidationReportDto } from '../bindings/ValidationReportDto';

// الواجهة تصل إلى النواة عبر هذا الملف فقط.

export interface SearchQuery {
  query: string;
  /** `Provider::provider_id()`: the only values the bridge accepts. */
  provider: string;
  gameVersion?: string;
  loader?: string;
  projectType?: string;
  limit?: number;
  offset?: number;
}

export interface PreviewToggleRequest {
  /** جذر النسخة، لا مجلد mods مباشرة. */
  instanceRoot: string;
  action: 'disable' | 'enable';
  /** مسارات نسبية داخل mods من `LocalFactDto.relPath`، يُحلّها Rust تحت <instanceRoot>/mods. */
  files: string[];
}

export interface RemoveContentRequest {
  /** جذر النسخة، لا مجلد mods مباشرة. */
  instanceRoot: string;
  /** مسارات نسبية داخل mods من `LocalFactDto.relPath`؛ لا أسماء مطلقة. */
  files: string[];
}

export function getAppInfo(): Promise<AppInfo> {
  return invoke<AppInfo>('app_info');
}

/** The last cached tag snapshot, or the offline fallback. Never fetches. */
export function getMetadata(): Promise<MetadataDto> {
  return invoke<MetadataDto>('get_metadata');
}

/** Called once at startup: fetch from Modrinth and persist to api_cache. */
export function refreshMetadata(): Promise<MetadataDto> {
  return invoke<MetadataDto>('refresh_metadata');
}

export function searchProjects(query: SearchQuery): Promise<SearchPageDto> {
  return invoke<SearchPageDto>('search_projects', {
    query: {
      query: query.query,
      provider: query.provider,
      gameVersion: query.gameVersion ?? null,
      loader: query.loader ?? null,
      projectType: query.projectType ?? 'mod',
      limit: query.limit ?? 20,
      offset: query.offset ?? 0,
    },
  });
}

/**
 * F-165: opens the project's own page in the system browser — the old app's
 * `QDesktopServices.openUrl` on its URL column. The URL is checked in Rust
 * (https, catalogue hosts only); a refusal or an opener failure is a typed
 * error, never a silent no-op.
 */
export function openProjectUrl(url: string): Promise<void> {
  return invoke<void>('open_project_url', { url });
}

/**
 * F-015: opens a CurseForge file's own page in the system browser, for a
 * plan entry blocked by `downloadUrl: null`. The webview sends the parts
 * only (slug + file id); Rust builds and allowlists the URL itself, so a
 * provider-supplied URL is never opened verbatim. Refusals and opener
 * failures are typed errors.
 */
export function openFilePage(provider: string, slug: string, fileId: string): Promise<void> {
  return invoke<void>('open_file_page', { provider, slug, fileId });
}

/**
 * F-164. A project's versions, for the inspector's list.
 *
 * Read-only and provider-backed: this answers "what versions exist", never
 * "what would a download do" (that is `buildInstallPlan`). The target narrows
 * the list when the screen already knows it; an empty value sends no filter.
 */
export function listProjectVersions(
  provider: string,
  projectId: string,
  gameVersion?: string,
  loader?: string,
): Promise<ProjectVersionDto[]> {
  return invoke<ProjectVersionDto[]>('list_project_versions', {
    provider,
    projectId,
    gameVersion: gameVersion?.trim() || null,
    loader: loader?.trim() || null,
  });
}

/** معاينة فقط: لا تكتب ولا تنزّل. `projects` أسماءٌ لـModrinth ومعرّفات رقمية لـCurseForge؛
 *  مزوّد واحد يجيب الطلب كله. */
export function buildInstallPlan(
  projects: string[],
  provider: string,
  gameVersion: string,
  loader: string,
  instanceRoot?: string,
): Promise<InstallPlanDto> {
  return invoke<InstallPlanDto>('build_install_plan', {
    projects,
    provider,
    gameVersion,
    loader,
    instanceRoot: instanceRoot ?? null,
  });
}

/**
 * F-097..F-100. Reads the instance folder and answers with the axes.
 *
 * The target is passed because compatibility is decided against this
 * instance's own Minecraft version and loader; an empty string means "not
 * known", which the scan reports as `unknown`, never as incompatible.
 */
export function scanInstance(
  instanceRoot: string,
  gameVersion: string,
  loader: string,
): Promise<InstanceSnapshotDto> {
  return invoke<InstanceSnapshotDto>('scan_instance', { instanceRoot, gameVersion, loader });
}

/**
 * F-095: the read-only validation report for one registered instance.
 *
 * The id, not the folder: the checks read the registry row (source, name,
 * recorded target), and only the row has them. Nothing is repaired or written;
 * the report is the whole answer.
 */
export function validateInstance(instanceId: string): Promise<ValidationReportDto> {
  return invoke<ValidationReportDto>('validate_instance', { instanceId });
}

// --- Content staleness (F-168) -------------------------------------------
//
// The watcher is read-only and lives in Rust; the webview only asks it to
// start and receives one typed event per coalesced burst. One watch at a
// time: asking for a new instance replaces the old watcher, so nothing keeps
// running for an instance the screen left.

/**
 * Arms the watcher for `instanceRoot`'s content folders. Advisory: a failed
 * arm degrades to no hint, never to a broken screen, so callers may ignore
 * the rejection.
 */
export function watchInstanceContent(instanceRoot: string): Promise<void> {
  return invoke<void>('watch_instance_content', { instanceRoot });
}

/** Stops the current watcher (the instance changed or the screen closed). */
export function stopInstanceContentWatch(): Promise<void> {
  return invoke<void>('unwatch_instance_content');
}

/**
 * Subscribes to the watcher's typed signal. Returns the unlisten function;
 * it resolves once the subscription is live, so no early event is lost.
 */
export async function onContentStale(
  handler: (event: ContentStaleDto) => void,
): Promise<() => void> {
  return listen<ContentStaleDto>('content://stale', (e) => handler(e.payload));
}

/**
 * فحص تحديثات للقراءة فقط: يقرأ قفل النسخة ويسأل المزوّد، ولا يكتب شيئًا.
 * التثبيت الفعلي للتحديث خارج هذه الشريحة.
 */
export function checkInstanceUpdates(req: CheckUpdatesRequest): Promise<UpdatePreviewDto> {
  return invoke<UpdatePreviewDto>('check_instance_updates', { req });
}

/**
 * خطة تثبيت التحديث (F-121): قراءة فقط، وتعطي رمزًا (`token`) يلزم أن يعود
 * مع التأكيد؛ إن تغيّر القفل أو المجلد بينهما يُرفض التثبيت.
 */
export function previewUpdateInstall(
  req: UpdateInstallPlanRequest,
): Promise<UpdateInstallPlanDto> {
  return invoke<UpdateInstallPlanDto>('preview_update_install', { req });
}

/** التثبيت الفعلي (F-121..F-123): الخطة تُعاد بناؤها في Rust قبل أي كتابة. */
export function executeUpdateInstall(req: ApplyUpdateRequest): Promise<UpdateInstallResultDto> {
  return invoke<UpdateInstallResultDto>('execute_update_install', { req });
}

/** تنزيل فقط (F-124): ملفات جاهزة في مجلد داخل النسخة، ولا يُلمس `mods/`. */
export function executeUpdateDownloadOnly(
  req: ApplyUpdateRequest,
): Promise<UpdateDownloadResultDto> {
  return invoke<UpdateDownloadResultDto>('execute_update_download_only', { req });
}

/**
 * جدول الأهداف (F-125..F-127): قراءة فقط. لكل مشروع صفّ بثمانية أعمدة، مع
 * الهدف المشترك المقترح (F-126) وتقرير التنظيف (F-127).
 */
export function planTargetVersions(req: TargetPlanRequest): Promise<TargetPlanDto> {
  return invoke<TargetPlanDto>('plan_target_versions', { req });
}

/** التجربة الجافة الإلزامية لتنظيف القفل (F-130): لا تكتب شيئاً. */
export function previewLockPrune(req: PrunePlanRequest): Promise<PrunePlanDto> {
  return invoke<PrunePlanDto>('preview_lock_prune', { req });
}

/**
 * الحذف الفعلي (F-130): `expectedDigest` من التجربة الجافة، ويُعاد بناء الخطة
 * في Rust قبل الكتابة؛ القفل الذي تحرّك يُرفض.
 */
export function executeLockPrune(req: ExecutePruneRequest): Promise<PruneReportDto> {
  return invoke<PruneReportDto>('execute_lock_prune', { req });
}

export function previewToggle(req: PreviewToggleRequest): Promise<TogglePlanDto> {
  return invoke<TogglePlanDto>('preview_toggle', {
    req: {
      instanceRoot: req.instanceRoot,
      action: req.action,
      files: req.files,
    },
  });
}

/** إعادة تسمية فقط؛ الخطة تُعاد بناؤها في Rust فلا يُوثق ما يصل من الواجهة. */
export function executeToggle(req: PreviewToggleRequest): Promise<ToggleResultDto[]> {
  return invoke<ToggleResultDto[]>('execute_toggle', {
    req: {
      instanceRoot: req.instanceRoot,
      action: req.action,
      files: req.files,
    },
  });
}

/** معاينة الحذف الآمن: تُقرأ الحراسات فقط، ولا يُنشأ مجلد النسخ. */
export function previewRemoveContent(req: RemoveContentRequest): Promise<RemovePlanDto> {
  return invoke<RemovePlanDto>('preview_remove_content', {
    req: {
      instanceRoot: req.instanceRoot,
      files: req.files,
    },
  });
}

/** نقل إلى مجلد نسخ احتياطي مؤرّخ؛ الخطة تُعاد بناؤها في Rust. */
export function executeRemoveContent(
  req: RemoveContentRequest & { confirmation: string },
): Promise<RemoveRunDto> {
  return invoke<RemoveRunDto>('execute_remove_content', {
    req: {
      instanceRoot: req.instanceRoot,
      files: req.files,
      confirmation: req.confirmation,
    },
  });
}

// --- Instances (F-101..F-104) -------------------------------------------
//
// Both create commands take the same intent. Rust rebuilds the plan, so a
// folder taken between preview and confirm fails there rather than here.

export function listInstances(): Promise<InstanceSummaryDto[]> {
  return invoke<InstanceSummaryDto[]>('list_instances');
}

export function planCreateInstance(req: CreateInstanceRequest): Promise<CreateInstancePlanDto> {
  return invoke<CreateInstancePlanDto>('plan_create_instance', { req });
}

export function executeCreateInstance(req: CreateInstanceRequest): Promise<InstanceSummaryDto> {
  return invoke<InstanceSummaryDto>('execute_create_instance', { req });
}

export function linkInstance(req: LinkInstanceRequest): Promise<InstanceSummaryDto> {
  return invoke<InstanceSummaryDto>('link_instance', { req });
}

/** Crashed instance creates awaiting a decision (F-146). */
export function listPendingCreates(): Promise<CreateRecoveryDto[]> {
  return invoke<CreateRecoveryDto[]>('list_pending_creates');
}

/** `operationId` only: core derives the folder from the record, never from the webview. */
export function finishCreate(operationId: string): Promise<InstanceSummaryDto> {
  return invoke<InstanceSummaryDto>('finish_create', { operationId });
}

/**
 * Builds the progress channel a Command collects its stream through.
 *
 * Tauri deserializes this argument as a String in the `__CHANNEL__:<id>` form
 * (`tauri/src/ipc/channel.rs`), and the payload is JSON-stringified, so a bare
 * function arrives as nothing at all and the Command is rejected before it
 * runs. A `Channel` is the counterpart that produces that id. Checking the
 * wire form here turns the generic rejection into a message naming the cause.
 */
function progressChannel<T>(onEvent: (event: T) => void): Channel<T> {
  const channel = new Channel<T>(onEvent);
  const wire = channel.toJSON();
  if (typeof wire !== 'string' || !wire.startsWith('__CHANNEL__:')) {
    throw new Error(
      `progress channel did not serialize to __CHANNEL__:<id> (got ${String(wire)})`,
    );
  }
  return channel;
}

/**
 * F-063. Runs the install plan and streams progress.
 *
 * The channel is the progress; the returned promise resolves when every item has
 * settled. The handler is attached before invoking, since messages sent before
 * a handler exists are not replayed.
 *
 * `async` on purpose: a channel that cannot be built is a rejection the screen
 * already knows how to show, not a synchronous throw out of a click handler.
 */
export async function executeInstall(
  req: InstallRequest,
  onEvent: (e: InstallEventDto) => void,
): Promise<InstallResultDto> {
  const channel = progressChannel<InstallEventDto>(onEvent);
  return invoke<InstallResultDto>('execute_install', {
    req,
    onEvent: channel,
  });
}

/**
 * F-036. Asks the install currently running to stop.
 *
 * `true` when an install was registered — this plants the flag the batch
 * checks, and the cancelled batch then reports itself through the channel and
 * through the `cancelled` error the install promise rejects with. Asking with
 * nothing running is a normal race, so the answer is data, not an error.
 */
export function cancelActiveInstall(): Promise<boolean> {
  return invoke<boolean>('cancel_active_install');
}

// --- download history (F-152, F-153) ------------------------------------
//
// The queue is a channel and dies with the window; this is the part that
// survives a restart. Reading is one page at a time (`limit`), newest first.

/** The four outcomes the log records. */
export type DownloadHistoryStatus = 'success' | 'skipped' | 'failed' | 'cancelled';

export interface DownloadHistoryQuery {
  /** Absent means "every outcome". */
  status?: DownloadHistoryStatus;
  /** Matched against slug, title, filename and project id. */
  search?: string;
  limit?: number;
}

export function listDownloadHistory(
  query: DownloadHistoryQuery = {},
): Promise<DownloadHistoryEntryDto[]> {
  return invoke<DownloadHistoryEntryDto[]>('list_download_history', {
    query: {
      status: query.status ?? null,
      search: query.search ?? '',
      limit: query.limit ?? 200,
    },
  });
}

/** Deletes the whole log; the answer is how many rows went. */
export function clearDownloadHistory(): Promise<number> {
  return invoke<number>('clear_download_history');
}

// --- the unified operations view (F-145) --------------------------------
//
// Read-only, across kinds. Reading is a scan of the journal's own records; the
// assessor takes one operation id and never a path, because the target, the
// instance and the disk evidence all come from the record.

/** Every record the journal holds, newest first - terminal ones included -
 * plus the files the scan could not read. */
export function listOperations(): Promise<OperationsListingDto> {
  return invoke<OperationsListingDto>('list_operations');
}

/**
 * F-145: what one record's disk holds, plus the action of the surface that
 * already owns its kind (empty when none exists). A stale row is the typed
 * `notFound`, so the screen can answer with Refresh.
 */
export function assessOperation(operationId: string): Promise<OperationAssessmentDto> {
  return invoke<OperationAssessmentDto>('assess_operation', { operationId });
}

// --- CurseForge API key (ADR 0004 2-1) -----------------------------------
//
// The value goes in only. Both answers carry the source and the path, never
// the key: there is deliberately no command that returns it.

/** Where the live key came from, and the file the screen may point at. */
export function curseforgeKeyStatus(): Promise<CurseForgeKeyDto> {
  return invoke<CurseForgeKeyDto>('curseforge_key_status');
}

/** Writes the key and answers with the status of the file it wrote. */
export function saveCurseforgeKey(key: string): Promise<CurseForgeKeyDto> {
  return invoke<CurseForgeKeyDto>('save_curseforge_key', { key });
}

// --- App paths and diagnostics (F-151) ----------------------------------
//
// The roots are resolved once in Rust and only read here. The open action
// takes a kind, never a path: the webview cannot name a folder for the
// process to reveal.

/** The four roots `openAppFolder` accepts. */
export type AppFolderKind = 'data' | 'config' | 'cache' | 'logs';

/** The resolved roots, the open database file, its size and its schema. */
export function appPaths(): Promise<AppPathsDto> {
  return invoke<AppPathsDto>('app_paths');
}

/** Opens one of the app's own folders in the system file manager. */
export function openAppFolder(kind: AppFolderKind): Promise<void> {
  return invoke<void>('open_app_folder', { kind });
}

// --- Legacy import (F-181) ----------------------------------------------
//
// One explicit read. Nothing is imported and nothing is written into the old
// home: the answer is a report. An absolute `overrideHome` is the escape hatch
// for a portable old install the app cannot discover; a relative one is
// refused in Rust rather than resolved against our own directory.

/** Scans the old application's data and returns what a future import could
 *  read. Read-only, on demand, never at startup. */
export function scanLegacyImport(overrideHome?: string): Promise<LegacyScanDto> {
  const value = overrideHome?.trim();
  return invoke<LegacyScanDto>('scan_legacy_import', {
    overrideHome: value ? value : null,
  });
}

/** What registering `selected` would do. Writes nothing: it is the dry run. */
export function planLegacyImport(
  overrideHome: string | undefined,
  selected: string[],
): Promise<LegacyImportPlanDto> {
  const value = overrideHome?.trim();
  return invoke<LegacyImportPlanDto>('plan_legacy_import', {
    overrideHome: value ? value : null,
    selected,
  });
}

/**
 * Registers the selected profiles in our database, after backing it up.
 *
 * Rust re-scans and rebuilds the plan, so this list is a selection, never a
 * plan the screen could have edited into registering an unseen folder.
 */
export function executeLegacyImport(
  overrideHome: string | undefined,
  selected: string[],
): Promise<LegacyImportReportDto> {
  const value = overrideHome?.trim();
  return invoke<LegacyImportReportDto>('execute_legacy_import', {
    overrideHome: value ? value : null,
    selected,
  });
}

// --- Modpacks (.mrpack) -------------------------------------------------
//
// Plan then apply, the same shape `preview_toggle` and `execute_toggle` use.
// Both take the same paths: the apply re-reads the archive and rebuilds the
// plan in Rust, so a plan shown on screen is never sent back as truth. One
// token travels back with the confirm — the digest of the pack file the plan
// was built from — so a file replaced in between is refused instead of applied.

/** What a `.mrpack` would write into an instance. Writes nothing. */
export function planModpackInstall(req: ModpackInstallRequest): Promise<ModpackPlanDto> {
  return invoke<ModpackPlanDto>('plan_modpack_install', { req });
}

/**
 * Applies the pack and streams one `PackEventDto` per phase change.
 *
 * `req.packSha512` must be the `packSha512` of the plan the user confirmed: the
 * command recomputes the digest of the file it is about to read and refuses a
 * mismatch, so the applied archive is always the one that was shown.
 *
 * `phase` is an i18n key (`pack.phase.*`), never a display word. The returned
 * promise resolves once every write has settled; the channel ends on `done`
 * or `failed`, so the screen follows the events rather than the promise.
 */
export async function executeModpackInstall(
  req: ModpackInstallRequest,
  onEvent: (e: PackEventDto) => void,
): Promise<ModpackApplyResultDto> {
  const channel = progressChannel<PackEventDto>(onEvent);
  return invoke<ModpackApplyResultDto>('execute_modpack_install', {
    req,
    onEvent: channel,
  });
}

// --- Pack export (F-081, F-082) ------------------------------------------
//
// The mirror image of install: the instance is the source and the archive is
// the destination. Same plan-then-write rule, with the lock's digest as the
// token that binds a confirm to the preview the user read.

/** What an export would put in the archive. Writes nothing. */
export function planModpackExport(req: ModpackExportRequest): Promise<ModpackExportPlanDto> {
  return invoke<ModpackExportPlanDto>('plan_modpack_export', { req });
}

/**
 * Writes the reviewed pack to `outputPath` (from the save dialog).
 *
 * `expectedLockSha512` must be the plan's `lockSha512`: the command re-plans
 * against the disk and refuses an instance whose lock moved, so the archive is
 * always built from the instance the user previewed.
 */
export function writeModpackExport(
  req: ModpackExportWriteRequest,
): Promise<ModpackExportSummaryDto> {
  return invoke<ModpackExportSummaryDto>('write_modpack_export', { req });
}

/**
 * Top-level instance folders an export can carry under `overrides/`.
 *
 * Read-only and registry-gated. Empty on an instance with nothing configurable,
 * which is the honest answer — not an error.
 */
export function listExportFolders(instanceRoot: string): Promise<string[]> {
  return invoke<string[]>('list_export_folders', { instanceRoot });
}

// --- Export archive import (F-157, F-158) ---------------------------------
//
// The archive carries `export_manifest.json` (F-157) — this app's own audit
// record — and the import reads it metadata-only before anything is created.
// The same token rule binds the two steps: the preview's `packSha512` digest
// must come back with the confirm, so an archive swapped in between is
// refused instead of installed.

/**
 * F-158: previews one of this app's export archives, metadata-only.
 *
 * Nothing is extracted or written; the manifest and index are read from the
 * file and cross-checked (same name and version id). A foreign archive, a
 * malformed manifest or a newer schema version is a typed error
 * (`notOurExport`, `newerSchema`), never a partial read.
 */
export function previewModpackExportArchive(
  req: ExportArchivePreviewRequest,
): Promise<ExportArchivePreviewDto> {
  return invoke<ExportArchivePreviewDto>('preview_modpack_export_archive', { req });
}

/**
 * F-158: imports the archive as a new instance, streaming one
 * `PackEventDto` per phase change.
 *
 * `req.packSha512` must be the preview's `packSha512`; the command re-gates
 * the archive against both the digest and the manifest, creates the instance
 * through the registry, and only then applies the pack — the same apply path
 * `executeModpackInstall` takes. A refusal before the create leaves nothing
 * on disk.
 */
export async function executeModpackArchiveImport(
  req: ExportArchiveImportRequest,
  onEvent: (e: PackEventDto) => void,
): Promise<ModpackApplyResultDto> {
  const channel = progressChannel<PackEventDto>(onEvent);
  return invoke<ModpackApplyResultDto>('execute_modpack_archive_import', {
    req,
    onEvent: channel,
  });
}

// --- Pack recovery (F-076/F-146) -----------------------------------------
//
// An interrupted apply is described by a journal record (`core/src/modpack/
// recovery.rs`); this is what the UI sends back: one TOKEN, the operation id.
// The root, the archive and the staging tree all come from the record, so the
// webview can never name a folder for core to act on — the same rule
// `finishCreate` follows. `pendingPackRecoveries` is read-only; a failed read
// must never be reported as broken instances, so callers treat it as advisory.

/** Interrupted pack applies still awaiting a decision. Nothing is written
 * until one of the two commands below is chosen. */
export function pendingPackRecoveries(): Promise<PackRecoveryDto[]> {
  return invoke<PackRecoveryDto[]>('pending_pack_recoveries');
}

/**
 * Finishes an interrupted apply, streaming the apply's own channel.
 *
 * `phase` is an i18n key (`pack.phase.*`), never a display word. The returned
 * promise resolves once every write settled, but the DTO's `state` is what
 * closes the case: `completed` means the record ended, and anything else — a
 * failed file leaves the record `running` — keeps the instance half applied
 * and the banner standing.
 *
 * `operationId` only, never a path.
 */
export async function recoverPackApply(
  operationId: string,
  onEvent: (e: PackEventDto) => void,
): Promise<PackRecoveryResultDto> {
  const channel = progressChannel<PackEventDto>(onEvent);
  return invoke<PackRecoveryResultDto>('recover_pack_apply', {
    operationId,
    onEvent: channel,
  });
}

/** Closes the case without touching the instance (journal-only, no channel). */
export function dismissPackApply(operationId: string): Promise<void> {
  return invoke<void>('dismiss_pack_apply', { operationId });
}

/** Opens a registered instance folder. The path is checked in Rust against the
 * registry; the webview cannot name an arbitrary folder. */
export function openInstanceFolder(root: string): Promise<void> {
  return invoke<void>('open_instance_folder', { root });
}

/** Removes the standard folders that are still empty and closes the record. */
export function abandonCreate(operationId: string): Promise<number> {
  return invoke<number>('abandon_create', { operationId });
}

// --- Backup & restore (F-113..F-115, F-118) ------------------------------
//
// A backup is a dated folder inside the instance and the folder is the truth,
// so nothing here caches: every call reads the disk. Two rules bind the confirm
// to what the user was shown — `RestorePlanDto.manifestSha256` is the token the
// execute call sends back, and `confirmation` is the word `RESTORE` typed in
// the dialog and checked again in Rust.

/** Dated backups of one instance, newest first. Read-only. */
export function listInstanceBackups(instanceRoot: string): Promise<BackupListDto> {
  return invoke<BackupListDto>('list_instance_backups', { instanceRoot });
}

/**
 * Copies the instance into a new dated folder and streams progress.
 *
 * `includeSaves` is stated explicitly by the caller (unticked by default); a
 * backup never infers it from `saves/` existing.
 */
export async function executeInstanceBackup(
  req: BackupRequest,
  onEvent: (e: BackupEventDto) => void,
): Promise<BackupResultDto> {
  const channel = progressChannel<BackupEventDto>(onEvent);
  return invoke<BackupResultDto>('execute_instance_backup', { req, onEvent: channel });
}

/** What a restore would do, entry by entry, including the blocked ones. */
export function planInstanceRestore(req: RestorePreviewRequest): Promise<RestorePlanDto> {
  return invoke<RestorePlanDto>('plan_instance_restore', { req });
}

/**
 * Applies the reviewed restore.
 *
 * `expectedManifestSha256` must be the plan's token and `confirmation` the
 * typed word; both are re-checked in Rust, and a mismatch writes nothing.
 */
export async function executeInstanceRestore(
  req: RestoreExecuteRequest,
  onEvent: (e: RestoreEventDto) => void,
): Promise<RestoreRunDto> {
  const channel = progressChannel<RestoreEventDto>(onEvent);
  return invoke<RestoreRunDto>('execute_instance_restore', { req, onEvent: channel });
}

/**
 * Stops the backup or restore running on this instance.
 *
 * One call for both: the run is addressed by its instance root, and the per-root
 * lock allows one copy at a time. The copy polls the flag between groups and
 * between files, so the stop lands inside a file rather than at the end. `true`
 * means a run was there to stop; `false` is the ordinary race between the click
 * and the run's own end — data, not an error.
 */
export function cancelInstanceTransfer(instanceRoot: string): Promise<boolean> {
  return invoke<boolean>('cancel_instance_transfer', { instanceRoot });
}

/** The worlds under `saves/`, read-only. A missing folder is an answer, not an error. */
export function previewInstanceWorlds(instanceRoot: string): Promise<WorldsPreviewDto> {
  return invoke<WorldsPreviewDto>('preview_instance_worlds', { instanceRoot });
}

/** Safety folders a restore left behind. Advisory: never repairs anything. */
export function pendingInstanceRestores(instanceRoot: string): Promise<PendingRestoreDto[]> {
  return invoke<PendingRestoreDto[]>('pending_instance_restores', { instanceRoot });
}

/** Turn any error `invoke` rejects with into an IpcError (Tauri rejects with the serialized value itself). */
export function toIpcError(e: unknown): IpcError {
  if (typeof e === 'object' && e !== null && 'code' in e && 'message' in e) {
    return e as IpcError;
  }
  return { code: 'internal', message: String(e) };
}
