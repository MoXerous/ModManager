import { useState } from 'react';
import { useTranslation } from 'react-i18next';
// Aliased: the component has an `open: boolean` prop, from the shadcn Dialog
// convention, and it shadows the plugin's `open` inside this function.
import { open as openFolderPicker } from '@tauri-apps/plugin-dialog';
import { cn } from 'cn';

import type { CreateInstancePlanDto } from '../../bindings/CreateInstancePlanDto';
import type { CreateInstanceRequest } from '../../bindings/CreateInstanceRequest';
import type { LinkInstanceRequest } from '../../bindings/LinkInstanceRequest';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { ErrorState, LoadingState } from '../../components/state';
import {
  executeCreateInstance,
  linkInstance,
  planCreateInstance,
  toIpcError,
} from '../../lib/ipc';
import { useMetadata } from '../metadata';

type Mode = 'create' | 'link';

/** The disabled first option is a placeholder, not an empty value: re-picking
 *  "Custom value…" must be a real change event even when the row starts empty. */
const PLACEHOLDER = '__placeholder__';
const CUSTOM = '__custom__';

interface Props {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onDone: () => void;
}

/**
 * Board 12 / F-106: "link instead of create", because creating over somebody's
 * Minecraft folder is the mistake this dialog exists to prevent.
 *
 * Create is plan-first: the preview lists the folders Rust will create, and
 * `execute_create_instance` rebuilds that plan itself, so a folder taken in
 * between fails there rather than being written over.
 */
export function NewInstanceDialog({ open, onOpenChange, onDone }: Props) {
  const { t } = useTranslation();
  const { gameVersions, loaders } = useMetadata();
  const [mode, setMode] = useState<Mode>('create');
  const [name, setName] = useState('');
  const [root, setRoot] = useState('');
  const [minecraftVersion, setMinecraftVersion] = useState('');
  const [loader, setLoader] = useState('');
  // The rows open on a disabled placeholder, so the metadata-backed lists are
  // what the user sees. "Custom value…" is a separate real option that reveals
  // the free-text field. Typed text lives apart from the selected list token so
  // picking another token can never overwrite it.
  const [versionCustom, setVersionCustom] = useState(false);
  const [loaderCustom, setLoaderCustom] = useState(false);
  const [versionCustomText, setVersionCustomText] = useState('');
  const [loaderCustomText, setLoaderCustomText] = useState('');
  const [plan, setPlan] = useState<CreateInstancePlanDto | null>(null);
  const [error, setError] = useState<ReturnType<typeof toIpcError> | null>(null);
  const [busy, setBusy] = useState(false);

  const reset = () => {
    setPlan(null);
    setError(null);
    setBusy(false);
  };

  const createRequest = (): CreateInstanceRequest => ({
    name: name.trim(),
    root: root.trim(),
    minecraftVersion: (versionCustom ? versionCustomText : minecraftVersion).trim() || null,
    loader: (loaderCustom ? loaderCustomText : loader).trim() || null,
  });

  const preview = () => {
    setBusy(true);
    setError(null);
    planCreateInstance(createRequest())
      .then(setPlan)
      .catch((e) => setError(toIpcError(e)))
      .finally(() => setBusy(false));
  };

  const confirm = () => {
    setBusy(true);
    setError(null);
    executeCreateInstance(createRequest())
      .then(() => {
        reset();
        onDone();
        onOpenChange(false);
      })
      .catch((e) => setError(toIpcError(e)))
      .finally(() => setBusy(false));
  };

  const link = () => {
    const req: LinkInstanceRequest = { name: name.trim(), root: root.trim() };
    setBusy(true);
    setError(null);
    linkInstance(req)
      .then(() => {
        reset();
        onDone();
        onOpenChange(false);
      })
      .catch((e) => setError(toIpcError(e)))
      .finally(() => setBusy(false));
  };

  /**
   * Any edit invalidates the plan and the last error: both describe a root the
   * user has just changed, and showing either now would be showing a truth
   * about a folder that is no longer the one they mean.
   */
  const change =
    (setter: (value: string) => void) =>
    (value: string): void => {
      setter(value);
      setPlan(null);
      setError(null);
    };

  /** A closed pick writes a list token, the placeholder clears the row, and
   *  "Custom value…" reveals the free-text field. The custom text has its own
   *  state, so no list pick can overwrite what the user typed. */
  const chooseFromList =
    (setter: (value: string) => void, setCustom: (custom: boolean) => void) =>
    (value: string): void => {
      setPlan(null);
      setError(null);
      if (value === CUSTOM) {
        setCustom(true);
      } else if (value === PLACEHOLDER) {
        setCustom(false);
        setter('');
      } else {
        setCustom(false);
        setter(value);
      }
    };

  /**
   * The native folder picker. A cancelled dialog resolves to `null`, which is
   * not an error and must leave the field exactly as it was — an error banner
   * for "the user changed their mind" is noise.
   */
  const pickRoot = async () => {
    const picked = await openFolderPicker({
      directory: true,
      multiple: false,
      title: t('instance.dialog.fieldRoot'),
    });
    if (typeof picked === 'string' && picked.length > 0) {
      change(setRoot)(picked);
    }
  };

  const ready = name.trim().length > 0 && root.trim().length > 0;

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogHeader>
        <DialogTitle>{t('instance.dialog.title')}</DialogTitle>
        <DialogDescription>{t(`instance.dialog.modeHint.${mode}`)}</DialogDescription>
      </DialogHeader>
      <DialogContent
        showCloseButton={false}
        className="w-[560px] max-w-[calc(100%-2rem)] gap-3.5"
      >
        <div className="flex rounded-segmented border border-border bg-surface-sunken p-0.5">
          {(['create', 'link'] as const).map((m) => (
            <button
              key={m}
              type="button"
              role="radio"
              aria-checked={mode === m}
              onClick={() => {
                setMode(m);
                setPlan(null);
                setError(null);
              }}
              className={cn(
                'flex-1 rounded-control px-2.5 py-[3px] text-small',
                mode === m ? 'bg-accent text-foreground' : 'text-muted-foreground',
              )}
            >
              {t(`instance.dialog.mode.${m}`)}
            </button>
          ))}
        </div>

        <Field label={t('instance.dialog.fieldName')}>
          <input
            value={name}
            onChange={(e) => change(setName)(e.target.value)}
            aria-label={t('instance.dialog.fieldName')}
            className="h-8 w-full rounded-control border border-input bg-transparent px-3 text-body outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
          />
        </Field>

        <Field label={t('instance.dialog.fieldRoot')} htmlFor="instance-root">
          {/* The picker fills the field but does not replace it: a typed path is
              still the fastest route, and the field must stay readable and
              editable. The absolute-path rule stays in `plan_create` — the
              webview is untrusted input, so a friendly picker is not a guard. */}
          <div className="flex gap-2">
            <input
              id="instance-root"
              value={root}
              onChange={(e) => change(setRoot)(e.target.value)}
              dir="ltr"
              className="h-8 min-w-0 flex-1 rounded-control border border-input bg-transparent px-3 font-mono text-body outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
            />
            <Button
              type="button"
              variant="outline"
              onClick={pickRoot}
              aria-label={t('instance.dialog.actionBrowse')}
            >
              {t('instance.dialog.actionBrowse')}
            </Button>
          </div>
        </Field>

        {mode === 'create' && (
          <div className="flex gap-3.5">
            <Field
              label={t('instance.dialog.fieldVersion')}
              htmlFor="instance-version"
              className="flex-1"
            >
              <select
                id="instance-version"
                dir="ltr"
                value={versionCustom ? CUSTOM : minecraftVersion || PLACEHOLDER}
                onChange={(e) =>
                  chooseFromList(setMinecraftVersion, setVersionCustom)(e.target.value)
                }
                className="h-8 w-full rounded-control border border-input bg-surface-sunken px-2 text-body text-foreground outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
              >
                <option value={PLACEHOLDER} disabled>
                  {t('instance.dialog.selectPlaceholder')}
                </option>
                {gameVersions.map((version) => (
                  <option key={version} value={version}>
                    {version}
                  </option>
                ))}
                <option value={CUSTOM}>{t('instance.dialog.customValue')}</option>
              </select>
              {versionCustom && (
                <input
                  value={versionCustomText}
                  onChange={(e) => change(setVersionCustomText)(e.target.value)}
                  dir="ltr"
                  aria-label={t('instance.dialog.fieldVersion')}
                  aria-description={t('instance.dialog.customHint')}
                  title={t('instance.dialog.customHint')}
                  className="h-8 w-full rounded-control border border-input bg-transparent px-3 font-mono text-body outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
                />
              )}
            </Field>
            <Field
              label={t('instance.dialog.fieldLoader')}
              htmlFor="instance-loader"
              className="flex-1"
            >
              <select
                id="instance-loader"
                dir="ltr"
                value={loaderCustom ? CUSTOM : loader || PLACEHOLDER}
                onChange={(e) => chooseFromList(setLoader, setLoaderCustom)(e.target.value)}
                className="h-8 w-full rounded-control border border-input bg-surface-sunken px-2 text-body text-foreground outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
              >
                <option value={PLACEHOLDER} disabled>
                  {t('instance.dialog.selectPlaceholder')}
                </option>
                {loaders.map((id) => (
                  <option key={id} value={id}>
                    {id}
                  </option>
                ))}
                <option value={CUSTOM}>{t('instance.dialog.customValue')}</option>
              </select>
              {loaderCustom && (
                <input
                  value={loaderCustomText}
                  onChange={(e) => change(setLoaderCustomText)(e.target.value)}
                  dir="ltr"
                  aria-label={t('instance.dialog.fieldLoader')}
                  aria-description={t('instance.dialog.customHint')}
                  title={t('instance.dialog.customHint')}
                  className="h-8 w-full rounded-control border border-input bg-transparent px-3 font-mono text-body outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
                />
              )}
            </Field>
          </div>
        )}

        {plan && (
          <div className="flex flex-col gap-1 rounded-control border border-border bg-surface-sunken p-3">
            <span className="text-small font-semibold text-muted-foreground">
              {t('instance.dialog.planTitle')}
            </span>
            <ul className="flex flex-col gap-0.5">
              {plan.directories.map((dir) => (
                <li key={dir} dir="ltr" className="truncate font-mono text-caption text-foreground">
                  {dir}
                </li>
              ))}
            </ul>
          </div>
        )}

        {busy && <LoadingState />}
        {error && <ErrorState error={error} />}

        <div className="flex justify-end gap-2">
          <Button variant="outline" onClick={() => onOpenChange(false)} disabled={busy}>
            {t('state.action.cancel')}
          </Button>
          {mode === 'create' ? (
            plan ? (
              <Button onClick={confirm} disabled={busy}>
                {t('instance.dialog.actionCreate')}
              </Button>
            ) : (
              <Button onClick={preview} disabled={!ready || busy}>
                {t('instance.dialog.actionPreview')}
              </Button>
            )
          ) : (
            <Button onClick={link} disabled={!ready || busy}>
              {t('instance.dialog.actionLink')}
            </Button>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}

function Field({
  label,
  className,
  children,
  htmlFor,
}: {
  label: string;
  className?: string;
  children: React.ReactNode;
  /** Required when the control is not a direct child. A `<label>` that wraps
   *  its control also wraps everything beside it, so a Browse button in the
   *  same row is activated by a click on the label. */
  htmlFor?: string;
}) {
  if (htmlFor) {
    return (
      <div className={cn('flex flex-col gap-1', className)}>
        <label htmlFor={htmlFor} className="text-small text-muted-foreground">
          {label}
        </label>
        {children}
      </div>
    );
  }
  return (
    <label className={cn('flex flex-col gap-1', className)}>
      <span className="text-small text-muted-foreground">{label}</span>
      {children}
    </label>
  );
}