#!/usr/bin/env node
/**
 * Bulk install check: the "Install selected" action must hand the plan the
 * WHOLE selection it shows, not one project.
 *
 * Two layers, and the second one is deliberately stated:
 *
 *  1. Behavioural: `planProjectsFor` keeps only the provider on screen, and
 *     `planIds` turns 3 projects into 3 ids in the same order. This is the
 *     mapping both the plan and the install request carry.
 *  2. Source-text wiring: a dependency-free Node script cannot import a React
 *     component (no DOM, no JSX transform), so it asserts that BrowsePage and
 *     InstallPlanDialog still route their ids through `planIds`. Dropping
 *     either call site fails here even though the pure function still passes.
 *
 * It imports the same module the UI uses (no second implementation) and runs
 * on Node's type stripping, like `check-i18n-format.mjs` runs the real
 * formatter.
 *
 *   node scripts/test-bulk-install.mjs
 */
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createInstance } from 'i18next';

import { planIds, planProjectsFor } from '../src/app/browse/installSelection.ts';
import { numberFormatter } from '../src/lib/numberFormatter.mjs';

const project = (providerId, id) => ({ id, providerId, title: id });
const entry = (providerId, id) => ({
  key: `${providerId}:${id}`,
  project: project(providerId, id),
});

const selected = [
  entry('modrinth', 'sodium'),
  entry('curseforge', '238222'),
  entry('modrinth', 'iris'),
  entry('modrinth', 'lithium'),
];

// The behavioural assertion: 3 ticked rows become 3 ids, in tick order.
const three = [
  project('modrinth', 'sodium'),
  project('modrinth', 'iris'),
  project('modrinth', 'lithium'),
];
const ids = planIds(three);
assert.equal(ids.length, 3, `the plan must carry 3 ids, got ${ids.length}`);
assert.deepEqual(
  ids,
  ['sodium', 'iris', 'lithium'],
  'the plan ids must be exactly the selected ids, in order',
);

// The bulk selection goes through the same mapper, not a second mapping.
const modrinth = planProjectsFor(selected, 'modrinth');
assert.equal(
  modrinth.length,
  3,
  `the plan must carry every selected Modrinth project, got ${modrinth.length}`,
);
assert.deepEqual(
  planIds(modrinth),
  ['sodium', 'iris', 'lithium'],
  'every selected Modrinth id must reach the plan',
);

// The other provider is a different catalogue; its ids never ride along.
const curseforge = planProjectsFor(selected, 'curseforge');
assert.deepEqual(planIds(curseforge), ['238222'], 'a provider switch must never send the other provider ids');

// Nothing ticked: nothing to plan.
assert.deepEqual(planProjectsFor([], 'modrinth'), [], 'an empty selection plans nothing');
assert.deepEqual(planIds([]), [], 'an empty project list maps to no ids');

console.log('bulk-install: ok — 3 selected projects map to 3 plan ids, in order');

// ---- source-text wiring --------------------------------------------------
const readSource = (relative) => readFileSync(new URL(`../${relative}`, import.meta.url), 'utf8');

const browse = readSource('src/app/pages/BrowsePage.tsx');
assert.equal(
  /planIds\(\s*selectedForProvider\s*\)/.test(browse),
  true,
  'BrowsePage must map the bulk selection through planIds (count and gate)',
);
assert.equal(
  /selectedForProvider\.slice\s*\(/.test(browse),
  false,
  'BrowsePage must never narrow the bulk target with slice',
);

const dialog = readSource('src/app/pages/InstallPlanDialog.tsx');
const dialogMappings = [...dialog.matchAll(/planIds\(\s*projects\s*\)/g)];
assert.equal(
  dialogMappings.length,
  2,
  'InstallPlanDialog must map projects through planIds for buildInstallPlan AND executeInstall',
);

console.log('bulk-install: ok — both call sites still map through planIds');

// ---- the label -----------------------------------------------------------
// The button's count is the plan's count; the label has to say it in Arabic
// with Arabic-Indic digits while a RAW number still selects the plural form
// (the project's Formatter only formats; it never feeds Intl.PluralRules).
const read = (name) =>
  JSON.parse(readFileSync(new URL(`../src/i18n/${name}.json`, import.meta.url), 'utf8'));
const formatter = numberFormatter((value) => new Intl.NumberFormat('ar-EG').format(value));
const i18n = createInstance();
i18n.use(formatter);
await i18n.init({
  lng: 'ar',
  fallbackLng: 'en',
  resources: { ar: { translation: read('ar') }, en: { translation: read('en') } },
  interpolation: { escapeValue: false, alwaysFormat: true },
});

// One case per Arabic category, pinned to the exact text: a form that falls
// back to `_other`, loses its digits or swaps a word fails here.
const labels = [
  [0, 'لا شيء لتثبيته'],
  [1, 'ثبّت المحدد (١)'],
  [2, 'ثبّت المحدد (٢)'],
  [3, 'تثبيت المحدد (٣)'],
  [11, 'تثبيت المحدد (١١)'],
  [100, 'تثبيت المحدد (١٠٠)'],
];
for (const [count, expected] of labels) {
  assert.equal(
    i18n.t('browse.installSelected', { count }),
    expected,
    `unexpected Arabic label for count ${count}`,
  );
}

const noTarget = i18n.t('browse.installNoTarget');
assert.notEqual(noTarget, 'browse.installNoTarget', 'browse.installNoTarget is missing (ar)');
assert.notEqual(
  i18n.t('browse.installNoTarget', { lng: 'en' }),
  'browse.installNoTarget',
  'browse.installNoTarget is missing (en)',
);

console.log('bulk-install: ok — the six Arabic plural forms are exact, not just non-empty');
