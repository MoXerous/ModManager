import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useTranslation } from 'react-i18next';

import type { InstanceSummaryDto } from '../../bindings/InstanceSummaryDto';
import type { ProjectDto } from '../../bindings/ProjectDto';
import type { IpcError } from '../../bindings/IpcError';
import type { CurseForgeKeyDto } from '../../bindings/CurseForgeKeyDto';
import { Combobox } from '@/components/ui/Combobox';
import { Segmented } from '@/components/ui/Segmented';
import { Button } from '@/components/ui/button';
import { EmptyState, ErrorState, LoadingState } from '../../components/state';
import { Inspector } from '../browse/Inspector';
import {
  PAGING_DEBOUNCE_MS,
  RequestGate,
  SearchCache,
  debounce,
  queryKeyOf,
} from '../browse/paging';
import { ResultsTable } from '../browse/ResultsTable';
import { ResultsCards } from '../browse/ResultsCards';
import { ResultsList } from '../browse/ResultsList';
import { planIds, planProjectsFor } from '../browse/installSelection';
import { useBrowseSelection } from '../browse/selectionStore';
import { VIEW_MODES, type ViewMode } from '../browse/viewMode';
import { InstallPlanDialog } from './InstallPlanDialog';
import {
  curseforgeKeyStatus,
  listInstances,
  openProjectUrl,
  searchProjects,
  toIpcError,
} from '../../lib/ipc';
import { requestDownloadsTab } from '../downloadsTarget';
import {
  type ProviderId,
  PROVIDERS,
  getGameTarget,
  setGameTarget,
  setTargetInstance,
  useGameTarget,
} from '../gameTarget';
import { useMetadata } from '../metadata';

interface Props {
  /** Where to send the user once a download starts: the queue is the only
   *  thing that can show progress. */
  onInstalled: () => void;
  /** CurseForge cannot answer without a key, and that key is entered in
   *  Settings; the hint here is the shortest path there. */
  onOpenSettings: () => void;
}

/** One screenful. `offset` is a row count, so this is the page's stride. */
const PAGE_SIZE = 20;

/**
 * F-166: the search's project type, stated on both doors — the wire and the
 * cache key — so the two defaults can never drift apart.
 */
const PROJECT_TYPE = 'mod';

/**
 * F-166: the page cache outlives this screen. The component state dies on
 * remount, but "returning to the same query key must not refetch from
 * scratch" only holds if the answers stay somewhere; the selection store
 * already set the precedent of a module singleton.
 */
const searchCache = SearchCache.shared;

/**
 * Append a page without repeating a project.
 *
 * A catalogue is allowed to return the same project on two pages while its
 * ranking shifts; two React children with one key is a render error, and two
 * identical cards read as a bug even when they are not.
 */
function appendUnique(prev: ProjectDto[], next: ProjectDto[]): ProjectDto[] {
  const seen = new Set(prev.map((p) => `${p.providerId}:${p.id}`));
  return [...prev, ...next.filter((p) => !seen.has(`${p.providerId}:${p.id}`))];
}

export function BrowsePage({ onInstalled, onOpenSettings }: Props) {
  const { t } = useTranslation();
  const [query, setQuery] = useState('');
  // The version, the loader and the provider are shared with the queue: what
  // is filtered here is what gets installed there.
  const { gameVersion, loader, provider } = useGameTarget();
  // The lists come from the one startup refresh, not from frozen constants.
  const { gameVersions, loaders, source } = useMetadata();
  const [hits, setHits] = useState<ProjectDto[]>([]);
  // How the same hits are laid out. Local UI state only: it changes no query,
  // no selection and nothing on the wire, so it is never persisted.
  const [viewMode, setViewMode] = useState<ViewMode>('table');
  // `total` is what the catalogue says exists; `loaded` is how many rows this
  // screen has asked for, which is not `hits.length` when a page repeated a
  // project. Pagination follows `loaded`, so a duplicate can never skip a row.
  const [total, setTotal] = useState<number | null>(null);
  const [loaded, setLoaded] = useState(0);
  const [error, setError] = useState<IpcError | null>(null);
  const [moreError, setMoreError] = useState<IpcError | null>(null);
  const [searching, setSearching] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  // The projects whose plan is open. One array for both doors: a row's
  // Details tab wraps its single project, and the bulk action passes every
  // ticked project of the provider on screen. The dialog builds and shows
  // the plan; the controls only ask for it.
  const [planTargets, setPlanTargets] = useState<ProjectDto[] | null>(null);
  // The row the inspector is showing (F-164). A row click opens it; it keeps
  // the snapshot it was opened from, so a replaced result page does not blank
  // the pane mid-read.
  const [inspected, setInspected] = useState<ProjectDto | null>(null);
  const [instances, setInstances] = useState<InstanceSummaryDto[]>([]);
  const [target, setTarget] = useState('');
  // F-165: the URL column's opener failure. The cell is one click among rows,
  // so the error is a line, not a screen.
  const [urlError, setUrlError] = useState<IpcError | null>(null);
  // Advisory: a failed read must not stop a search, so this only gates the
  // hint. The real refusal happens in the command and renders through
  // ErrorState.
  const [keyStatus, setKeyStatus] = useState<CurseForgeKeyDto | null>(null);
  // F-166: a response whose request was superseded must never render. Tauri
  // `invoke()` has no AbortSignal, so the guard is a generation counter.
  const gateRef = useRef(new RequestGate());
  // The ticks live outside this screen (they survive a new search), so the
  // bulk action reads them through the store rather than through table state.
  const selection = useBrowseSelection();

  useEffect(() => {
    void curseforgeKeyStatus()
      .then(setKeyStatus)
      .catch(() => setKeyStatus(null));
  }, []);

  // The install has to land somewhere, and execute_install refuses an empty
  // root. The instances are already in the database; asking for one here is
  // smaller than teaching the queue to accept a path.
  //
  // shortcut: only registered instances are offered, with no way to type a
  // folder. Ceiling: an install cannot target a folder that is not an instance
  // yet. Upgrade path: share the New Instance dialog's folder picker once that
  // picker is worth extracting.
  useEffect(() => {
    // Not `void`-and-forget: an IPC failure here is an unhandled rejection in the
    // console and a select that silently stays empty, which reads as "you have
    // no instances" rather than "we could not ask".
    void listInstances()
      .then((rows) => {
        setInstances(rows);
        // The instance picked last is still the one the user means, even
        // after a page switch, and a value they typed for it stands with it.
        // An instance that is gone falls back to the first one.
        const remembered = getGameTarget().instanceId;
        const chosen = rows.find((i) => i.id === remembered) ?? rows[0] ?? null;
        setTarget(chosen?.id ?? '');
        // The instance knows its own version and loader, so it is what the
        // fields start from.
        setTargetInstance(chosen);
      })
      .catch((e) => setError(toIpcError(e)));
  }, []);

  /** Picking an instance sets the version and the loader from that instance. */
  const selectInstance = useCallback(
    (id: string) => {
      setTarget(id);
      setTargetInstance(instances.find((i) => i.id === id) ?? null);
    },
    [instances],
  );

  /** A different provider answers from a different catalogue, so the rows on
   *  screen are not answers to the new question: they go. The key hint
   *  re-reads with the rest of the page. */
  const selectProvider = useCallback(
    (next: ProviderId) => {
      setGameTarget({ provider: next });
      // F-166: the reset ends no request, so it ends them all: a page already
      // in flight for the old provider must not render over the new state.
      gateRef.current.invalidate();
      setHits([]);
      setTotal(null);
      setLoaded(0);
      setError(null);
      setMoreError(null);
      setInspected(null);
      void curseforgeKeyStatus()
        .then(setKeyStatus)
        .catch(() => setKeyStatus(null));
    },
    [],
  );

  /** The same rule for the facets: a result list is a claim about the version
   *  and the loader it was asked for. Editing either one leaves rows on screen
   *  that the next install cannot honour, because the install reads the facet,
   *  not the row. */
  const resetResults = useCallback(() => {
    // F-166: same as the provider switch — the in-flight answer is for a
    // question the user just changed.
    gateRef.current.invalidate();
    setHits([]);
    setTotal(null);
    setLoaded(0);
    setError(null);
    setMoreError(null);
    setInspected(null);
  }, []);

  const targetInstance = instances.find((i) => i.id === target) ?? null;
  const targetPath = targetInstance?.path ?? '';
  // Nothing to install into is not a state the button can be pressed in. An
  // empty version or loader is not either: core reads an empty version as
  // "any version" and installs the newest build of the fallback loader,
  // which may not match the instance at all. CurseForge without a key is the
  // same: the command refuses, so the button says so up front. A status that
  // could not be read is not evidence of a missing key, so it does not gate.
  const keyReady = provider !== 'curseforge' || keyStatus === null || keyStatus.hasKey;
  const canInstall =
    keyReady &&
    targetPath.length > 0 &&
    gameVersion.trim().length > 0 &&
    loader.trim().length > 0;

  // What the bulk action can send: `build_install_plan` answers for one
  // provider, so the count on the button is the rows of the provider on
  // screen and nothing else.
  const selectedForProvider = useMemo(
    () => planProjectsFor(selection.selected, provider),
    [selection, provider],
  );
  // The ids the dialog will send. The button's count and its gate both read
  // this one mapping, so the label can never promise more than the request.
  const selectedIds = useMemo(() => planIds(selectedForProvider), [selectedForProvider]);
  // "No target" covers both halves of the target: the instance (an empty root
  // is refused by core) and the two facets the plan reads. A missing
  // CurseForge key already has its own hint above, so it stays out of the
  // visible line. An empty selection is a local reason a sighted user can fix.
  const setupIncomplete =
    instances.length === 0 ||
    targetPath.length === 0 ||
    (keyReady && !canInstall);
  const installReason = setupIncomplete
    ? t('browse.installNoTarget')
    : selectedIds.length === 0
      ? t('browse.inspector.selectedEmpty')
      : !keyReady
        ? t('browse.curseforgeKeyMissing')
        : undefined;
  // One rule for both doors: the bulk action is the same gate as a Details
  // install, plus "there is something ticked".
  const installBlocked = selectedIds.length === 0 || !canInstall;

  /**
   * One page of results, at `offset`.
   *
   * Offset 0 is a new question: the old rows go before the request so a slow
   * answer cannot be mistaken for a filter over what was already there. A
   * larger offset appends, and a failed append leaves the rows the user is
   * reading in place — losing page one because page two timed out is worse
   * than a short page one.
   *
   * F-166: the page is served from the cache when the same question was
   * already answered (a manual refresh bypasses it), and the response is
   * dropped unless its request is still the newest one.
   */
  const runSearch = useCallback(
    (offset: number, options?: { refresh?: boolean }) => {
      const text = query.trim();
      if (text.length === 0) {
        return;
      }
      const key = queryKeyOf({
        query: text,
        provider,
        gameVersion: gameVersion.trim() || undefined,
        loader: loader.trim().toLowerCase() || undefined,
        // F-166: the wire and the cache key state the same type, so a future
        // modpack search cannot collide with a mod search.
        projectType: PROJECT_TYPE,
      });
      if (!options?.refresh) {
        const cached = searchCache.get(key, offset);
        if (cached) {
          // A cache hit is synchronous: no spinner, no round trip. The same
          // shape a fetch would have produced is applied at once. It is also
          // a reset that sends no request, so the in-flight one ends here —
          // its late answer must not land on top of the cached page.
          gateRef.current.invalidate();
          if (offset === 0) {
            setHits(cached.hits);
            setInspected(null);
          } else {
            setHits((prev) => appendUnique(prev, cached.hits));
          }
          setTotal(cached.total);
          setLoaded(cached.loaded);
          setError(null);
          setMoreError(null);
          setSearching(false);
          setLoadingMore(false);
          return;
        }
      }
      if (offset === 0) {
        setSearching(true);
        setHits([]);
        setTotal(null);
        setLoaded(0);
        setInspected(null);
      } else {
        setLoadingMore(true);
      }
      setError(null);
      setMoreError(null);
      const generation = gateRef.current.next();
      searchProjects({
        query: text,
        provider,
        // The facets are identifiers, not prose: an empty field means "no
        // filter", and "Fabric" typed with a capital is still the fabric facet.
        gameVersion: gameVersion.trim() || undefined,
        loader: loader.trim().toLowerCase() || undefined,
        projectType: PROJECT_TYPE,
        limit: PAGE_SIZE,
        offset,
      })
        .then((page) => {
          // F-166: a superseded request must never render. Replacing this
          // check with a set would put a late answer to the old question on
          // top of the new one.
          if (!gateRef.current.isCurrent(generation)) {
            return;
          }
          // A catalogue that says "more" and returns nothing would leave a
          // button whose only possible result is another empty page. The
          // requested offset is then the honest end of the list.
          const exhausted = page.hits.length === 0;
          const answeredTotal = exhausted ? offset : page.total;
          const answeredLoaded = offset + page.hits.length;
          searchCache.put(key, offset, {
            hits: page.hits,
            total: answeredTotal,
            loaded: answeredLoaded,
          });
          setTotal(answeredTotal);
          setLoaded(answeredLoaded);
          setHits((prev) => (offset === 0 ? page.hits : appendUnique(prev, page.hits)));
        })
        .catch((e) => {
          // A first page that failed has nothing to keep; an appended page
          // that failed still has the rows above the button.
          if (offset === 0) {
            setError(toIpcError(e));
          } else {
            setMoreError(toIpcError(e));
          }
        })
        .finally(() => {
          if (offset === 0) {
            setSearching(false);
          } else {
            setLoadingMore(false);
          }
        });
    },
    [gameVersion, loader, provider, query],
  );

  const search = useCallback(() => runSearch(0), [runSearch]);

  /**
   * F-166: the manual refresh. It bypasses the cache and throws the old
   * answers away, so the next search of the same question is a real fetch.
   */
  const refreshSearch = useCallback(() => {
    searchCache.clear();
    runSearch(0, { refresh: true });
  }, [runSearch]);

  const loadMore = useCallback(() => {
    if (!searching && !loadingMore) {
      runSearch(loaded);
    }
  }, [loaded, loadingMore, runSearch, searching]);

  // F-166: the scroll trigger is debounced once, outside the render: the
  // table calls it on every scroll frame, and only after 120 ms of quiet
  // does a request actually start. A ref keeps the wrapper calling the
  // current `loadMore` without rebuilding the debounce mid-scroll.
  const loadMoreRef = useRef(loadMore);
  useEffect(() => {
    loadMoreRef.current = loadMore;
  }, [loadMore]);
  const onNearEnd = useMemo(
    () => debounce(() => loadMoreRef.current(), PAGING_DEBOUNCE_MS),
    [],
  );
  useEffect(() => () => onNearEnd.cancel(), [onNearEnd]);

  /**
   * Opening the review is the only thing a click does: `execute_install` is
   * called from the dialog's confirm, after the plan has been read. The batch's
   * progress lives in the queue, which is where the successful install sends
   * the user.
   */
  const openPlan = useCallback((project: ProjectDto) => {
    // The Details tab is the one-project door to the same dialog; the bulk
    // action below opens it with the whole ticked set.
    setPlanTargets([project]);
  }, []);

  /** F-165: the URL cell opens the project page through the opener command;
   *  a refusal (unknown host, opener failure) is a line, not a dead click. */
  const openProjectPage = useCallback((project: ProjectDto) => {
    if (!project.webUrl) {
      return;
    }
    setUrlError(null);
    openProjectUrl(project.webUrl).catch((e) => setUrlError(toIpcError(e)));
  }, []);

  // A name, not a path: the list already shows where each instance is, and a
  // path in a dropdown is unreadable and would need truncation.
  const header = (
    <div className="px-5 pt-4">
      <h1 className="text-page-title font-semibold">{t('nav.browse')}</h1>
      <div className="mt-2.5 flex items-center gap-2">
        <input
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              search();
            }
          }}
          placeholder={t('browse.searchPlaceholder')}
          aria-label={t('browse.searchPlaceholder')}
          className="h-8 min-w-0 flex-1 rounded-control border border-input bg-surface-sunken px-2.5 text-body text-foreground outline-none placeholder:text-muted-foreground focus-visible:ring-[3px] focus-visible:ring-ring/50"
        />
        <Button type="button" onClick={search} disabled={searching}>
          {t('browse.actionSearch')}
        </Button>
        {/* F-166: the manual refresh — it invalidates the cache, so a repeat
            of the same question is a real fetch again. */}
        <Button
          type="button"
          variant="outline"
          onClick={refreshSearch}
          disabled={searching}
          aria-label={t('browse.actionRefresh')}
        >
          {t('browse.actionRefresh')}
        </Button>
      </div>
      <div className="mt-2.5 flex flex-wrap items-center gap-x-4 gap-y-2 text-small text-muted-foreground">
        <Segmented<ProviderId>
          label={t('browse.provider')}
          value={provider}
          options={PROVIDERS.map((id) => ({ value: id, label: t(`provider.${id}`) }))}
          onChange={selectProvider}
        />
        <Segmented<ViewMode>
          label={t('browse.view.label')}
          value={viewMode}
          options={VIEW_MODES.map((mode) => ({ value: mode, label: t(`browse.view.${mode}`) }))}
          onChange={setViewMode}
        />
        <div className="flex items-center gap-2">
          <label htmlFor="browse-version">{t('browse.fieldVersion')}</label>
          <Combobox
            id="browse-version"
            label={t('browse.fieldVersion')}
            value={gameVersion}
            onValueChange={(next) => {
              setGameTarget({ gameVersion: next });
              resetResults();
            }}
            options={gameVersions}
            className="w-32"
          />
        </div>
        <div className="flex items-center gap-2">
          <label htmlFor="browse-loader">{t('browse.fieldLoader')}</label>
          <Combobox
            id="browse-loader"
            label={t('browse.fieldLoader')}
            value={loader}
            onValueChange={(next) => {
              setGameTarget({ loader: next });
              resetResults();
            }}
            options={loaders}
            className="w-32"
          />
        </div>
      </div>
      {/* Where the two facet lists came from. A one-line, low-emphasis note:
          a stale cache or the built-in list is honest information, not an
          error, and it must not move any control in RTL. */}
      <p className="mt-1 text-caption text-muted-foreground">
        {t(`metadata.source.${source}`)}
      </p>
      {instances.length > 0 && (
        <label className="mt-2.5 flex items-center gap-2 text-small text-muted-foreground">
          {t('browse.target')}
          <select
            value={target}
            onChange={(e) => selectInstance(e.target.value)}
            aria-label={t('browse.target')}
            className="h-8 rounded-control border border-input bg-surface-sunken px-2 text-body text-foreground outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
          >
            {instances.map((i) => (
              <option key={i.id} value={i.id}>
                {i.name}
              </option>
            ))}
          </select>
        </label>
      )}
      {provider === 'curseforge' && keyStatus !== null && !keyStatus.hasKey && (
        <p
          role="status"
          className="mt-2.5 flex flex-wrap items-center gap-2 text-small text-muted-foreground"
        >
          {t('browse.curseforgeKeyMissing')}
          <Button type="button" variant="outline" size="sm" onClick={onOpenSettings}>
            {t('browse.openSettings')}
          </Button>
        </p>
      )}
    </div>
  );

  if (error) {
    return (
      <div className="flex flex-col">
        {header}
        <div className="px-5 pt-4">
          <ErrorState error={error} onRetry={search} />
        </div>
      </div>
    );
  }

  if (searching) {
    return (
      <div className="flex flex-col">
        {header}
        <LoadingState className="px-5 pt-6" />
      </div>
    );
  }

  if (total === null) {
    return (
      <div className="flex flex-col">
        {header}
        <EmptyState title={t('page.browse.emptyTitle')} body={t('page.browse.emptyBody')} />
      </div>
    );
  }

  return (
    <div className="flex h-full flex-col">
      {header}
      <p className="px-5 pt-3 text-small text-muted-foreground">
        {t('browse.results', { count: total })}
      </p>
      {/* The old results bar's "Download selected", always visible like it was:
          the count says what would go, the hint says why it cannot. It sits
          outside the three view components, so table, cards and list all use
          the same action. */}
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 px-5 pt-2">
        <Button
          type="button"
          onClick={() => {
            if (selectedIds.length > 0) {
              setPlanTargets(selectedForProvider);
            }
          }}
          disabled={installBlocked}
          aria-describedby={installReason ? 'browse-install-reason' : undefined}
        >
          {t('browse.installSelected', { count: selectedIds.length })}
        </Button>
        {installReason && (
          <p
            id="browse-install-reason"
            className={
              setupIncomplete || selectedIds.length === 0
                ? 'text-caption text-muted-foreground'
                : 'sr-only'
            }
          >
            {installReason}
          </p>
        )}
      </div>
      {urlError && (
        <p role="alert" className="px-5 text-small text-status-issue">
          {t('browse.openUrlFailed', { reason: t(`error.${urlError.code}`) })}
        </p>
      )}
      <div className="flex min-h-0 flex-1 px-5 pt-2">
        <div className="flex min-w-0 flex-1 flex-col">
          {hits.length === 0 ? (
            <EmptyState
              title={t('browse.noResultsTitle')}
              body={t('browse.noResultsBody')}
            />
          ) : (
            viewMode === 'table' ? (
              <ResultsTable
                rows={hits}
                onOpen={setInspected}
                onOpenUrl={openProjectPage}
                onNearEnd={onNearEnd}
              />
            ) : viewMode === 'cards' ? (
              <ResultsCards rows={hits} onOpen={setInspected} />
            ) : (
              <ResultsList rows={hits} onOpen={setInspected} />
            )
          )}
        </div>
        <Inspector
          project={inspected}
          gameVersion={gameVersion}
          loader={loader}
          canInstall={canInstall}
          onInstall={openPlan}
        />
      </div>
      {loaded < total && (
        <div className="flex flex-col items-start gap-1.5 px-5 py-3">
          {moreError && (
            <p role="alert" className="text-small text-status-issue">
              {t('browse.loadMoreFailed', { reason: t(`error.${moreError.code}`) })}
            </p>
          )}
          <Button type="button" variant="outline" onClick={loadMore} disabled={loadingMore}>
            {loadingMore ? t('browse.loadingMore') : t('browse.loadMore')}
          </Button>
        </div>
      )}

      <InstallPlanDialog
        open={planTargets !== null}
        projects={planTargets}
        instance={targetInstance}
        gameVersion={gameVersion}
        loader={loader}
        onClose={() => setPlanTargets(null)}
        onInstalled={() => {
          // Close before navigating: Browse unmounts on the page swap, and the
          // next visit must not find a dialog still open over new results.
          setPlanTargets(null);
          // The live queue never saw this batch — its events ran in this
          // dialog — so the honest destination is the log of what happened.
          requestDownloadsTab('history');
          onInstalled();
        }}
      />
    </div>
  );
}
