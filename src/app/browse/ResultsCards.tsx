import { useTranslation } from 'react-i18next';

import type { ProjectDto } from '../../bindings/ProjectDto';
import { formatNumber } from '../../lib/format';
import { dateCell, envCell, projectKey, statusCell } from './columns';

interface Props {
  rows: ProjectDto[];
  /** A card click opens the inspector, exactly as a table row click does. */
  onOpen: (project: ProjectDto) => void;
}

/**
 * F-165: the card view. The hits are the same objects the table renders; this
 * only lays them out differently. It is read-only — selection and favourites
 * stay in the table, where their checkboxes live — and asks for no data.
 */
export function ResultsCards({ rows, onOpen }: Props) {
  const { t } = useTranslation();
  return (
    <div
      role="list"
      className="grid min-h-0 flex-1 grid-cols-1 content-start gap-3 overflow-auto p-1 sm:grid-cols-2 xl:grid-cols-3"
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
            className="flex h-fit flex-col gap-1.5 rounded-control border border-border bg-surface-sunken p-3 text-start hover:border-accent focus-visible:ring-[3px] focus-visible:ring-ring/50"
          >
            <span className="truncate font-medium">{project.title}</span>
            <span className="flex flex-wrap gap-x-3 gap-y-1 text-small text-muted-foreground">
              <Field label={t('browse.col.type')} value={project.projectType} />
              <Field label={t('browse.col.status')} value={t(`browse.status.${statusCell(project)}`)} />
              <Field label={t('browse.col.version')} value={project.latestVersion ?? ''} ltr />
              <Field label={t('browse.col.date')} value={date ?? ''} ltr />
              <Field
                label={t('browse.col.env')}
                value={env ?? t('browse.env.unknown')}
                ltr
              />
              <Field
                label={t('browse.col.downloads')}
                value={formatNumber(project.downloads)}
              />
              <Field
                label={t('browse.col.followers')}
                value={formatNumber(project.followers)}
              />
              <Field label={t('browse.col.slug')} value={project.slug ?? ''} ltr />
            </span>
            {project.categories.length > 0 && (
              <span className="truncate text-caption text-muted-foreground">
                {project.categories.join(', ')}
              </span>
            )}
            {project.webUrl && (
              <span
                dir="ltr"
                title={project.webUrl}
                className="truncate text-caption text-muted-foreground"
              >
                {project.webUrl}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}

/** One labelled fact. Technical tokens stay left-to-right inside RTL. */
function Field({
  label,
  value,
  ltr = false,
}: {
  label: string;
  value: string;
  ltr?: boolean;
}) {
  if (value === '') {
    return null;
  }
  return (
    <span className="flex min-w-0 gap-1">
      <span className="shrink-0">{label}:</span>
      {ltr ? (
        <bdi dir="ltr" className="truncate">
          {value}
        </bdi>
      ) : (
        <span className="truncate">{value}</span>
      )}
    </span>
  );
}
