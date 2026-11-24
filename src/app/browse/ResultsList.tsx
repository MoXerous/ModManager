import { useTranslation } from 'react-i18next';

import type { ProjectDto } from '../../bindings/ProjectDto';
import { formatNumber } from '../../lib/format';
import { dateCell, envCell, projectKey, statusCell } from './columns';

interface Props {
  rows: ProjectDto[];
  /** A list row opens the inspector, exactly as a table row does. */
  onOpen: (project: ProjectDto) => void;
}

/**
 * F-165: the compact list view — one dense row per hit, in the same order and
 * from the same data as the table. Like the cards, it is read-only: selecting
 * and favouriting remain table actions, and nothing here fetches or mutates.
 */
export function ResultsList({ rows, onOpen }: Props) {
  const { t } = useTranslation();
  return (
    <div
      role="list"
      className="min-h-0 flex-1 divide-y divide-border overflow-auto"
      aria-label={t('browse.results', { count: rows.length })}
    >
      {rows.map((project) => {
        const env = envCell(project);
        const date = dateCell(project);
        return (
          <button
            key={projectKey(project)}
            type="button"
            role="listitem"
            onClick={() => onOpen(project)}
            className="flex w-full flex-col gap-0.5 px-2 py-2 text-start hover:bg-surface-sunken focus-visible:ring-[3px] focus-visible:ring-ring/50"
          >
            <span className="flex flex-wrap items-center gap-x-3 gap-y-0.5">
              <span className="min-w-0 truncate font-medium">{project.title}</span>
              <span className="text-small text-muted-foreground">{project.projectType}</span>
              <span className="text-small text-muted-foreground">
                {t(`browse.status.${statusCell(project)}`)}
              </span>
              {project.latestVersion && (
                <bdi dir="ltr" className="text-small text-muted-foreground">
                  {project.latestVersion}
                </bdi>
              )}
              {date && (
                <bdi dir="ltr" className="text-small text-muted-foreground">
                  {date}
                </bdi>
              )}
              <span className="text-small tabular-nums text-muted-foreground">
                {t('browse.col.downloads')}: {formatNumber(project.downloads)}
              </span>
              <span className="text-small tabular-nums text-muted-foreground">
                {t('browse.col.followers')}: {formatNumber(project.followers)}
              </span>
            </span>
            <span className="flex flex-wrap gap-x-3 gap-y-0.5 text-caption text-muted-foreground">
              {project.categories.length > 0 && (
                <span className="min-w-0 truncate">{project.categories.join(', ')}</span>
              )}
              {env && (
                <bdi dir="ltr">
                  {t('browse.col.env')}: {env}
                </bdi>
              )}
              {project.webUrl && (
                <bdi dir="ltr" title={project.webUrl} className="min-w-0 truncate">
                  {project.webUrl}
                </bdi>
              )}
            </span>
          </button>
        );
      })}
    </div>
  );
}
