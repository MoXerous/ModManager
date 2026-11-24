import { useCallback, useEffect, useMemo, useState } from 'react';
import type { TFunction } from 'i18next';
import { Trans, useTranslation } from 'react-i18next';

import type { InstanceSnapshotDto } from '../../bindings/InstanceSnapshotDto';
import type { IpcError } from '../../bindings/IpcError';
import type { LocalFactDto } from '../../bindings/LocalFactDto';
import type { TogglePlanDto } from '../../bindings/TogglePlanDto';
import type { UpdatePreviewDto } from '../../bindings/UpdatePreviewDto';
import type { UpdateStatusDto } from '../../bindings/UpdateStatusDto';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Segmented } from '@/components/ui/Segmented';
import { cn } from 'cn';
import { ErrorState, LoadingState } from '../../components/state';
import {
  checkInstanceUpdates,
  executeToggle,
  onContentStale,
  previewToggle,
  scanInstance,
  stopInstanceContentWatch,
  toIpcError,
  watchInstanceContent,
} from '../../lib/ipc';
import { formatBytes } from '../../lib/format';
import { VIEW_MODES, type ViewMode } from '../browse/viewMode';
import { type ProviderId, PROVIDERS, getGameTarget } from '../gameTarget';
import { ContentCards } from '../instances/ContentCards';
import { ContentList } from '../instances/ContentList';
import { afterRescan, isForInstance, markStale, type StalenessState } from '../instances/staleness';
import { InstanceBackup } from './InstanceBackup';
import { InstanceExport } from './InstanceExport';
import { InstanceTargetPlanner } from './InstanceTargetPlanner';
import { InstanceValidation } from './InstanceValidation';
import { RemoveDialog } from './RemoveDialog';
import { UpdateInstallDialog } from './UpdateInstallDialog';

type Action = 'enable' | 'disable';

/**
 * F-097: colour per class. Managed is the calm case; the other four each say
 * something the user may want to act on, so each gets its own token rather
 * than one blanket "warning" colour.
 */
function classClass(cls: string): string {
  switch (cls) {
    case 'managed':
      return 'text-status-success';
    case 'disabled':
      return 'text-status-disabled';
    case 'duplicate':
      return 'text-status-warning';
    case 'incompatible':
      return 'text-status-issue';
    default:
      return 'text-muted-foreground';
  }
}

function statusClass(status: UpdateStatusDto): string {
  switch (status) {
    case 'available':
      return 'text-status-update';
    case 'upToDate':
      return 'text-status-success';
    case 'unidentified':
      return 'text-status-disabled';
    case 'unsupported':
      return 'text-status-warning';
  }
}

/**
 * F-097: the class label carries its evidence as a tooltip, the way the old
 * app gave every class a reason string. External/unknown says *why* nothing
 * owns the file (no record by SHA-1, project or version); a compatibility
 * reason is added when one exists, because the two answer different questions
 * and a tooltip can hold both.
 */
function classTitle(m: LocalFactDto, t: TFunction): string | undefined {
  const parts: string[] = [];
  if (m.class === 'externalUnknown') {
    parts.push(t('details.classTip.externalUnknown'));
  }
  if (m.compatibilityReason) {
    parts.push(
      t(`details.compat.${m.compatibilityReason}`, { target: m.compatibilityTarget ?? '' }),
    );
  }
  return parts.length > 0 ? parts.join(' ') : undefined;
}

/**
 * The answer, and only the answer. It names the current file, the latest
 * version and a status word; installing is a separate dialog because it needs
 * a plan, the five-promise contract and a backup decision.
 */
function UpdateResults({
  preview,
  onInstall,
}: {
  preview: UpdatePreviewDto;
  onInstall: () => void;
}) {
  const { t } = useTranslation();
  const available = preview.candidates.filter((c) => c.status === 'available').length;
  const current = preview.candidates.filter((c) => c.status === 'upToDate').length;
  const unknown = preview.candidates.length - available - current;

  return (
    <div className="mt-2" aria-live="polite">
      {preview.warnings.map((warning) => (
        <p key={warning} className="text-caption text-status-warning">
          {t(`details.updates.warn.${warning}`)}
        </p>
      ))}

      {preview.checked > 0 ? (
        <>
          <p className="text-small">{t('details.updates.checked', { count: preview.checked })}</p>
          <p className="mt-0.5 text-caption text-muted-foreground">
            {t('details.updates.tally', { available, current, unknown })}
          </p>
          <ul className="mt-1.5 flex flex-col gap-1">
            {preview.candidates.map((c) => (
              <li
                key={c.filename}
                className="flex items-center gap-2 rounded-control bg-surface-sunken px-2.5 py-1.5 text-caption"
              >
                <span className="min-w-0 flex-1 truncate" title={c.filename} dir="auto">
                  {c.filename}
                </span>
                {c.latestVersionNumber && (
                  <span
                    dir="ltr"
                    className="shrink-0 font-mono text-muted-foreground"
                    title={c.latestFilename ?? undefined}
                  >
                    {c.latestVersionNumber}
                  </span>
                )}
                <span className={`shrink-0 ${statusClass(c.status)}`}>
                  {t(
                    `details.updates.status.${
                      c.status === 'available' ||
                      c.status === 'upToDate' ||
                      c.status === 'unidentified' ||
                      c.status === 'unsupported'
                        ? c.status
                        : 'unidentified'
                    }`,
                  )}
                </span>
              </li>
            ))}
          </ul>
          <div className="mt-1.5 text-caption text-muted-foreground">
            {available > 0 ? (
              <Button type="button" variant="outline" onClick={onInstall}>
                {t('details.updates.install')}
              </Button>
            ) : (
              <p>{t('details.updates.nothingToInstall')}</p>
            )}
          </div>
        </>
      ) : (
        preview.warnings.length === 0 && (
          <p className="text-caption text-muted-foreground">{t('details.updates.nothing')}</p>
        )
      )}
    </div>
  );
}

interface Props {
  /** The registry row's id: validation reads the row, not just the folder. */
  instanceId: string;
  root: string;
  /** The registry's name for this instance; only the export default uses it. */
  instanceName: string;
  /** The registered instance's own target; the check is worthless without it. */
  gameVersion: string | null;
  loader: string | null;
  onChanged: () => void;
}

/**
 * The one tab `screens.md` §6 keeps for instance details: installed content.
 * Validation is read-only and lives here as a report, never as a repair action
 * (features.md keeps F-095 at read-only). Backup, restore and export stayed
 * because each is a plan the user reviews before anything is written (F-081,
 * F-082, F-113..F-118), and their results leave the app or replace the folder.
 *
 * Toggle is preview-then-execute. The preview carries the refusals too, which
 * is the part worth showing: `allowed: false` with a `reason` is the only place
 * the user learns why a file was left alone.
 */
export function InstanceDetails({
  instanceId,
  root,
  instanceName,
  gameVersion,
  loader,
  onChanged,
}: Props) {
  const { t } = useTranslation();
  const [snap, setSnap] = useState<InstanceSnapshotDto | null>(null);
  const [error, setError] = useState<IpcError | null>(null);
  const [busy, setBusy] = useState(false);
  const [action, setAction] = useState<Action | null>(null);
  const [plan, setPlan] = useState<TogglePlanDto | null>(null);
  // The catalogue check is per provider; the Browse selection is a sensible
  // default, but changing it here must not silently re-point the search page.
  const [provider, setProvider] = useState<ProviderId>(() => getGameTarget().provider);
  const [updates, setUpdates] = useState<UpdatePreviewDto | null>(null);
  const [updatesError, setUpdatesError] = useState<IpcError | null>(null);
  const [updatesBusy, setUpdatesBusy] = useState(false);
  const [installOpen, setInstallOpen] = useState(false);
  /**
   * Selection is by `relPath`, not filename: `disabled_mods/c.jar` and a
   * top-level `c.jar` are two different files.
   */
  const [selected, setSelected] = useState<Set<string>>(() => new Set());
  const [removeOpen, setRemoveOpen] = useState(false);
  // F-168: the watcher's hint. Advisory only — a missed event is a missed
  // hint, never a broken screen, so arming and subscribing ignore failures.
  const [staleness, setStaleness] = useState<StalenessState>(() => ({ stale: false }));
  // F-168: the refresh's own failure. It must not replace the table (the rows
  // on screen are still what was last read), so it renders next to the hint.
  const [rescanError, setRescanError] = useState<IpcError | null>(null);
  // F-165: the same three layouts Browse offers. Display only — the scanned
  // facts and the selection set are shared, no view writes to the instance.
  const [contentView, setContentView] = useState<ViewMode>('table');

  // `any` and `unknown` are sentinels, not loaders: a provider can only filter
  // by a real one. The button stays disabled and the hint says why, rather
  // than sending a request whose only possible answer is an empty page.
  const targetLoader = (loader ?? '').trim().toLowerCase();
  const targetVersion = (gameVersion ?? '').trim();

  /**
   * F-168: the rescan. `markFresh` is the refresh button's intent: the hint
   * is cleared only when the scan actually succeeded — a failed scan has not
   * re-read the disk, so the hint keeps its grounds and the failure shows.
   */
  const load = useCallback(
    (options?: { markFresh?: boolean }) => {
      setError(null);
      setRescanError(null);
      scanInstance(root, targetVersion, targetLoader)
        .then((next) => {
          setSnap(next);
          if (options?.markFresh) {
            setStaleness((prev) => afterRescan(prev, true));
          }
          // A rescan is the truth about what exists; keep only selections that
          // still point at a file, so a removal cannot leave a ghost selected.
          setSelected((prev) => {
            const live = new Set(next.mods.map((m) => m.relPath));
            const pruned = new Set([...prev].filter((p) => live.has(p)));
            return pruned.size === prev.size ? prev : pruned;
          });
        })
        .catch((e) => {
          const ipc = toIpcError(e);
          setError(ipc);
          setRescanError(ipc);
        });
    },
    [root, targetVersion, targetLoader],
  );

  useEffect(load, [load]);

  // F-168: arm the watcher while this screen is open, and tear it down when
  // the instance changes or the screen closes — the one watch at a time is
  // Rust's decision, this only asks for it.
  useEffect(() => {
    void watchInstanceContent(root).catch(() => undefined);
    let unlisten: (() => void) | null = null;
    void onContentStale((event) => {
      if (isForInstance(event.instanceRoot, root)) {
        setStaleness(markStale);
      }
    })
      .then((stop) => {
        unlisten = stop;
      })
      .catch(() => undefined);
    return () => {
      unlisten?.();
      void stopInstanceContentWatch().catch(() => undefined);
    };
  }, [root]);

  const selectedFiles = useMemo(() => {
    if (!snap) {
      return [];
    }
    return snap.mods
      .filter((m) => selected.has(m.relPath))
      .map((m) => m.relPath);
  }, [snap, selected]);

  // The scan reports each file's relative path, and the command takes paths
  // inside the instance's mods folder - so the two line up with no path
  // building on this side. A bare filename would miss `disabled_mods/`.
  const relPaths = snap?.mods.map((m) => m.relPath) ?? [];

  const preview = (a: Action) => {
    setBusy(true);
    setError(null);
    previewToggle({ instanceRoot: root, action: a, files: relPaths })
      .then((p) => {
        setPlan(p);
        setAction(a);
      })
      .catch((e) => setError(toIpcError(e)))
      .finally(() => setBusy(false));
  };

  const apply = () => {
    if (!action) {
      return;
    }
    setBusy(true);
    executeToggle({ instanceRoot: root, action, files: relPaths })
      .then(() => {
        setPlan(null);
        setAction(null);
        load();
        onChanged();
      })
      .catch((e) => setError(toIpcError(e)))
      .finally(() => setBusy(false));
  };

  // `any` and `unknown` are sentinels, not loaders: a provider can only filter
  // by a real one. The button stays disabled and the hint says why, rather
  // than sending a request whose only possible answer is an empty page.
  const hasTarget =
    targetVersion !== '' &&
    targetLoader !== '' &&
    targetLoader !== 'any' &&
    targetLoader !== 'unknown';

  const checkUpdates = () => {
    if (!hasTarget || updatesBusy) {
      return;
    }
    setUpdatesBusy(true);
    setUpdatesError(null);
    // A result belongs to the request that produced it. Keeping the old table
    // under "the check failed" reads as if it were the answer to this check.
    setUpdates(null);
    checkInstanceUpdates({
      instanceRoot: root,
      provider,
      gameVersion: targetVersion,
      loader: targetLoader,
    })
      .then(setUpdates)
      .catch((e) => setUpdatesError(toIpcError(e)))
      .finally(() => setUpdatesBusy(false));
  };

  const chooseProvider = (next: ProviderId) => {
    setProvider(next);
    // A result belongs to the provider that produced it; keeping it after a
    // switch would show one catalogue's answer under another's name.
    setUpdates(null);
    setUpdatesError(null);
  };

  // Only a failed *load* replaces the view. A failed toggle keeps the table:
  // the user pressed one button, and losing the whole list to a refusal from
  // that button reads as data loss rather than as an error.
  if (error && !snap) {
    return (
      <div className="px-5 pt-4">
        <ErrorState error={error} onRetry={load} />
      </div>
    );
  }
  if (!snap) {
    return <LoadingState className="px-5 pt-6" />;
  }

  const disabledCount = snap.mods.filter((m) => m.disabled).length;
  const total = snap.mods.length;
  const allSelected = total > 0 && selected.size === total;
  const someSelected = selected.size > 0 && !allSelected;

  const toggleRow = (relPath: string) => {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(relPath)) {
        next.delete(relPath);
      } else {
        next.add(relPath);
      }
      return next;
    });
  };

  const toggleAll = () => {
    setSelected(
      allSelected ? new Set() : new Set(snap.mods.map((m) => m.relPath)),
    );
  };

  return (
    <div className="flex flex-col">
      <div className="flex items-center gap-2.5 px-5 pt-4">
        <h2 className="text-body font-semibold">{t('details.installedContent')}</h2>
        <span className="text-small text-muted-foreground">{t('details.count', { count: total })}</span>
        <div className="ms-auto flex flex-wrap items-center gap-2">
          {staleness.stale && (
            <span role="status" className="text-caption text-status-warning">
              {t('details.staleHint')}
            </span>
          )}
          {/* F-168: the manual refresh — the hint is cleared by the rescan's
              success, not by the click, so a failed scan keeps the hint and
              shows why next to it. */}
          <Button
            type="button"
            variant="outline"
            disabled={busy}
            onClick={() => load({ markFresh: true })}
          >
            {t('details.actionRefresh')}
          </Button>
          {total > 0 && (
            <span className="me-1 flex items-center gap-1.5 text-caption text-muted-foreground">
              <Checkbox
                id="select-all-installed"
                checked={allSelected ? true : someSelected ? 'indeterminate' : false}
                onCheckedChange={toggleAll}
                aria-label={t('details.selectAll')}
              />
              <label htmlFor="select-all-installed" className="cursor-pointer">
                {t('details.selectAll')}
              </label>
            </span>
          )}
          <Button
            type="button"
            variant="outline"
            // Nothing left to enable is `disabledCount === 0`, not
            // `=== total`: those two are opposite states, and writing `total`
            // here disables the button exactly when it is most useful.
            disabled={busy || total === 0 || disabledCount === 0}
            onClick={() => preview('enable')}
          >
            {t('details.actionEnable')}
          </Button>
          <Button
            type="button"
            variant="outline"
            // The mirror image: nothing left to disable means everything is
            // already disabled, so this is `=== total`, not `=== 0`.
            disabled={busy || total === 0 || disabledCount === total}
            onClick={() => preview('disable')}
          >
            {t('details.actionDisable')}
          </Button>
          <Button
            type="button"
            variant="outline"
            className="text-status-issue"
            disabled={busy || selected.size === 0}
            onClick={() => setRemoveOpen(true)}
          >
            {t('details.actionRemove')}
          </Button>
        </div>
      </div>

      {rescanError && (
        <p role="alert" className="px-5 pt-2 text-small text-status-issue">
          {t('details.rescanFailed', { reason: t(`error.${rescanError.code}`) })}
        </p>
      )}

      {/* The check is its own card, not one more button in the toggle row:
          it carries a provider choice and a result table, and mixing those
          with "enable/disable all" would make two different questions look
          like one. */}
      <div className="mx-5 mt-3 rounded-control border border-border bg-card px-3 py-2.5">
        <div className="flex items-center gap-2">
          <span className="text-body font-semibold">{t('details.updates.title')}</span>
          <Button
            type="button"
            variant="outline"
            className="ms-auto"
            aria-busy={updatesBusy}
            disabled={updatesBusy || !hasTarget}
            onClick={checkUpdates}
          >
            {updatesBusy ? t('details.updates.checking') : t('details.updates.check')}
          </Button>
        </div>
        <div className="mt-2">
          <Segmented<ProviderId>
            label={t('details.updates.provider')}
            value={provider}
            options={PROVIDERS.map((id) => ({ value: id, label: t(`provider.${id}`) }))}
            onChange={chooseProvider}
          />
        </div>
        <p className="mt-1.5 text-caption text-muted-foreground">{t('details.updates.readOnly')}</p>
        {!hasTarget && (
          <p className="mt-1 text-caption text-status-warning">{t('details.updates.needsTarget')}</p>
        )}
        {updatesError && (
          <p role="alert" className="mt-2 text-small text-status-issue">
            {t('details.updates.failed', { reason: t(`error.${updatesError.code}`) })}
          </p>
        )}
        {updates && <UpdateResults preview={updates} onInstall={() => setInstallOpen(true)} />}
      </div>

      {/* F-095: the folder-health report. Read-only by design, so it sits
          beside the other read-only checks rather than in an action row. */}
      <InstanceValidation instanceId={instanceId} />

      {/* The target planner answers the other question: what this instance
          becomes at another Minecraft version. It is separate from the update
          check because the two answer differently even for the same file. */}
      <InstanceTargetPlanner
        root={root}
        gameVersion={targetVersion}
        loader={targetLoader}
        provider={provider}
        onChanged={onChanged}
      />

      {/* The pack leaves the app, so it gets its own review card rather than a
          menu item: the preview is the only place the user sees what will and
          will not travel before a file is written. */}
      <InstanceExport
        root={root}
        instanceName={instanceName}
        gameVersion={gameVersion}
        loader={loader}
      />

      {/* F-113/F-114/F-115/F-118: the copy lives inside the instance, so it is
          shown next to the folder it describes rather than in a global screen. */}
      <InstanceBackup root={root} />

      {/* F-099/F-100: findings about the folder, not about one file. Shown
          once above the list rather than repeated on every affected row. */}
      {snap.contentWarnings.length > 0 && (
        <div className="mx-5 mt-3 rounded-control border border-status-warning/40 bg-card px-3 py-2.5">
          <ul className="flex flex-col gap-1">
            {snap.contentWarnings.map((w) => (
              <li
                key={`${w.kind}:${w.relPath ?? ''}:${w.key ?? ''}`}
                className="text-caption text-status-warning"
              >
                {/* F-097/F-099/F-100: the filename and the identity key are
                    latin technical tokens inside an Arabic sentence. A bare
                    `{{token}}` reverses them in RTL (`sha1:da39…` reads
                    `…39ad:1ahs`), so each one is isolated with `bdi dir="ltr"`. */}
                {w.kind === 'managedHashMismatch' ? (
                  <Trans
                    i18nKey="details.warn.managedHashMismatch"
                    values={{ name: w.relPath ?? '' }}
                    components={{ token: <bdi dir="ltr" className="font-mono" /> }}
                  />
                ) : (
                  <Trans
                    i18nKey={
                      w.keyKind === 'sha1'
                        ? 'details.warn.duplicateLocalIdentity.sha1'
                        : 'details.warn.duplicateLocalIdentity.project'
                    }
                    values={{ key: w.key ?? '' }}
                    components={{ token: <bdi dir="ltr" className="font-mono" /> }}
                  />
                )}
              </li>
            ))}
          </ul>
        </div>
      )}

      {plan && (
        <div className="mx-5 mt-3 rounded-control border border-border bg-card px-4 py-3">
          <p className="text-body">
            {t('details.plan', {
              shown: plan.entries.filter((e) => e.allowed).length,
              hidden: plan.entries.filter((e) => !e.allowed).length,
            })}
          </p>
          <ul className="mt-2 flex flex-col gap-1">
            {plan.entries.map((e) => (
              <li
                key={e.filename}
                className="flex items-center gap-2 text-caption"
                title={e.reason || undefined}
              >
                <span
                  className={
                    e.allowed
                      ? 'text-muted-foreground'
                      : 'text-status-issue'
                  }
                >
                  {e.allowed ? e.filename : `${e.filename} — ${e.reason}`}
                </span>
              </li>
            ))}
          </ul>
          <div className="mt-3 flex gap-2">
            <Button type="button" onClick={apply} disabled={busy}>
              {t('details.actionApply')}
            </Button>
            <Button
              type="button"
              variant="outline"
              onClick={() => {
                setPlan(null);
                setAction(null);
              }}
              disabled={busy}
            >
              {t('state.action.cancel')}
            </Button>
          </div>
        </div>
      )}

      {/* F-165: the switch sits with the list it controls, away from the
          enable/disable/remove row above. It changes only how the same local
          facts are laid out. */}
      <div className="mx-5 mt-3">
        <Segmented<ViewMode>
          label={t('instance.content.view.label')}
          value={contentView}
          options={VIEW_MODES.map((mode) => ({
            value: mode,
            label: t(`instance.content.view.${mode}`),
          }))}
          onChange={setContentView}
        />
      </div>

      {total === 0 ? (
        <p className="px-5 pt-4 text-small text-muted-foreground">{t('details.empty')}</p>
      ) : contentView === 'table' ? (
        <ul className="flex flex-col gap-1.5 px-5 py-4">
          {snap.mods.map((m) => (
            <li
              key={m.relPath}
              className={cn(
                'flex items-center gap-2.5 rounded-control border px-3 py-2',
                selected.has(m.relPath)
                  ? 'border-primary/40 bg-surface-sunken'
                  : 'border-border bg-card',
              )}
            >
              <Checkbox
                checked={selected.has(m.relPath)}
                onCheckedChange={() => toggleRow(m.relPath)}
                aria-label={t('details.selectRow', { name: m.filename })}
              />
              <span
                className={
                  m.disabled ? 'text-caption text-status-disabled' : 'text-caption text-muted-foreground'
                }
              >
                {m.resourceType}
              </span>
              <span className="min-w-0 flex-1">
                <span className="block truncate text-body" dir="auto">
                  {m.filename}
                </span>
                {m.relPath.includes('/') && (
                  <span
                    className="block truncate font-mono text-caption text-muted-foreground"
                    dir="ltr"
                  >
                    {m.relPath}
                  </span>
                )}
                {/* F-099: the keys are the evidence for the Duplicate class, so
                    they belong on the row that carries it — not only in the
                    folder-wide warning above. */}
                {m.duplicateKeys.length > 0 && (
                  <span
                    className="flex flex-wrap items-center gap-x-2 text-caption text-status-warning"
                    title={t('details.duplicateKeys')}
                  >
                    {m.duplicateKeys.map((k) => (
                      <bdi key={k.key} dir="ltr" className="font-mono">
                        {k.key}
                      </bdi>
                    ))}
                  </span>
                )}
              </span>
              {/* F-097: the derived class, and why when it is a compatibility
                  verdict. The axes stay in the data; this is only the label. */}
              <span
                className={cn('shrink-0 text-caption', classClass(m.class))}
                title={classTitle(m, t)}
              >
                {t(`details.class.${m.class}`)}
              </span>
              {m.hashMismatch && (
                <span className="shrink-0 text-caption text-status-warning">
                  {t('details.badge.hashMismatch')}
                </span>
              )}
              <span dir="ltr" className="font-mono text-caption text-muted-foreground">
                {formatBytes(m.size)}
              </span>
            </li>
          ))}
        </ul>
      ) : contentView === 'cards' ? (
        <ContentCards mods={snap.mods} selected={selected} onSelect={toggleRow} />
      ) : (
        <ContentList mods={snap.mods} selected={selected} onSelect={toggleRow} />
      )}

      {removeOpen && (
        <RemoveDialog
          root={root}
          files={selectedFiles}
          onClose={() => setRemoveOpen(false)}
          onRemoved={() => {
            setSelected(new Set());
            load();
            onChanged();
          }}
        />
      )}

      {installOpen && (
        <UpdateInstallDialog
          root={root}
          gameVersion={targetVersion}
          loader={targetLoader}
          provider={provider}
          onClose={() => setInstallOpen(false)}
          onApplied={() => {
            // The scan the table shows is now stale: files were replaced.
            setUpdates(null);
            load();
            onChanged();
          }}
        />
      )}
    </div>
  );
}
