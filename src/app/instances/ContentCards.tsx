import type { TFunction } from 'i18next';
import { useTranslation } from 'react-i18next';

import type { LocalFactDto } from '../../bindings/LocalFactDto';
import { formatBytes } from '../../lib/format';
import { Checkbox } from '@/components/ui/checkbox';
import { cn } from 'cn';

/**
 * The props the installed-content table in InstanceDetails uses: the scanned
 * facts, the local selection set and the row-selection callback. Cards and
 * list are alternate layouts over the same facts — selection is still UI-only
 * (it feeds the plan dialogs above), and neither view touches a file.
 */
export interface InstalledContentProps {
  mods: LocalFactDto[];
  selected: ReadonlySet<string>;
  onSelect: (relPath: string) => void;
}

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

/** The class label carries its evidence, as the table's tooltip does. */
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

/** F-165-style card view for local facts: one card per scanned file. */
export function ContentCards({ mods, selected, onSelect }: InstalledContentProps) {
  const { t } = useTranslation();
  return (
    <div
      role="list"
      aria-label={t('details.installedContent')}
      className="grid grid-cols-1 content-start gap-2 px-5 py-4 sm:grid-cols-2 xl:grid-cols-3"
    >
      {mods.map((m) => (
        <div
          key={m.relPath}
          role="listitem"
          className={cn(
            'flex h-fit flex-col gap-1.5 rounded-control border px-3 py-2',
            selected.has(m.relPath)
              ? 'border-primary/40 bg-surface-sunken'
              : 'border-border bg-card',
          )}
        >
          <span className="flex items-start gap-2">
            <Checkbox
              checked={selected.has(m.relPath)}
              onCheckedChange={() => onSelect(m.relPath)}
              aria-label={t('details.selectRow', { name: m.filename })}
            />
            {/* Filename and relative path are Latin technical tokens: keep
                them left-to-right inside an Arabic sentence. */}
            <bdi
              dir="ltr"
              title={m.filename}
              className="block min-w-0 flex-1 truncate text-body"
            >
              {m.filename}
            </bdi>
          </span>
          {m.relPath.includes('/') && (
            <bdi dir="ltr" className="block truncate font-mono text-caption text-muted-foreground">
              {m.relPath}
            </bdi>
          )}
          <span className="flex flex-wrap items-center gap-x-2 gap-y-1">
            <bdi
              dir="ltr"
              className={cn(
                'text-caption',
                m.disabled ? 'text-status-disabled' : 'text-muted-foreground',
              )}
            >
              {m.resourceType}
            </bdi>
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
            <bdi dir="ltr" className="ms-auto font-mono text-caption text-muted-foreground">
              {formatBytes(m.size)}
            </bdi>
          </span>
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
        </div>
      ))}
    </div>
  );
}
