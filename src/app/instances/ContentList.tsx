import type { TFunction } from 'i18next';
import { useTranslation } from 'react-i18next';

import { formatBytes } from '../../lib/format';
import { Checkbox } from '@/components/ui/checkbox';
import { cn } from 'cn';
import type { InstalledContentProps } from './ContentCards';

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

function classTitle(
  m: InstalledContentProps['mods'][number],
  t: TFunction,
): string | undefined {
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

/** The compact alternate layout: one dense row per scanned file, same props. */
export function ContentList({ mods, selected, onSelect }: InstalledContentProps) {
  const { t } = useTranslation();
  return (
    <div
      role="list"
      aria-label={t('details.installedContent')}
      className="mx-5 divide-y divide-border py-2"
    >
      {mods.map((m) => (
        <div
          key={m.relPath}
          role="listitem"
          className={cn(
            'flex flex-wrap items-center gap-x-3 gap-y-1 px-2 py-1.5',
            selected.has(m.relPath) && 'bg-surface-sunken',
          )}
        >
          <Checkbox
            checked={selected.has(m.relPath)}
            onCheckedChange={() => onSelect(m.relPath)}
            aria-label={t('details.selectRow', { name: m.filename })}
          />
          <bdi dir="ltr" title={m.filename} className="min-w-0 truncate text-body">
            {m.filename}
          </bdi>
          {m.relPath.includes('/') && (
            <bdi dir="ltr" className="min-w-0 truncate font-mono text-caption text-muted-foreground">
              {m.relPath}
            </bdi>
          )}
          <bdi
            dir="ltr"
            className={cn(
              'text-small',
              m.disabled ? 'text-status-disabled' : 'text-muted-foreground',
            )}
          >
            {m.resourceType}
          </bdi>
          <span
            className={cn('shrink-0 text-small', classClass(m.class))}
            title={classTitle(m, t)}
          >
            {t(`details.class.${m.class}`)}
          </span>
          {m.hashMismatch && (
            <span className="shrink-0 text-caption text-status-warning">
              {t('details.badge.hashMismatch')}
            </span>
          )}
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
          <bdi dir="ltr" className="ms-auto font-mono text-caption text-muted-foreground">
            {formatBytes(m.size)}
          </bdi>
        </div>
      ))}
    </div>
  );
}
