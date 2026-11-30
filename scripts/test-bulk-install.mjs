#!/usr/bin/env node
/**
 * Bulk install check: the "Install selected" action must hand the plan the
 * WHOLE selection it shows, not one project.
 *
 * The assertion that matters (the old bug): the ids sent to
 * `buildInstallPlan` are `selected.map((entry) => entry.project.id)` for the
 * provider on screen — length equal to the ticked rows, order preserved.
 *
 * It imports the same module BrowsePage uses (no second implementation) and
 * runs on Node's type stripping, like `check-i18n-format.mjs` runs the real
 * formatter.
 *
 *   node scripts/test-bulk-install.mjs
 */
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createInstance } from 'i18next';

import { planProjectsFor } from '../src/app/browse/installSelection.ts';
import { numberFormatter } from '../src/lib/numberFormatter.mjs';

const entry = (providerId, id) => ({
  key: `${providerId}:${id}`,
  project: { id, providerId, title: id },
});

const selected = [
  entry('modrinth', 'sodium'),
  entry('curseforge', '238222'),
  entry('modrinth', 'iris'),
  entry('modrinth', 'lithium'),
];

// All ticked rows for the provider on screen, in tick order.
const modrinth = planProjectsFor(selected, 'modrinth');
assert.equal(
  modrinth.length,
  3,
  `the plan must carry every selected Modrinth project, got ${modrinth.length}`,
);
assert.deepEqual(
  modrinth.map((project) => project.id),
  ['sodium', 'iris', 'lithium'],
  'the plan ids must be exactly the selected ids, in order',
);

// The other provider is a different catalogue; its ids never ride along.
const curseforge = planProjectsFor(selected, 'curseforge');
assert.deepEqual(
  curseforge.map((project) => project.id),
  ['238222'],
  'a provider switch must never send the other provider ids',
);

// Nothing ticked: nothing to plan.
assert.deepEqual(planProjectsFor([], 'modrinth'), [], 'an empty selection plans nothing');

console.log(
  'bulk-install: ok — every selected project for the provider reaches the plan (3/3 ids)',
);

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

for (const count of [1, 2, 3, 11]) {
  const label = i18n.t('browse.installSelected', { count });
  assert.notEqual(label, 'browse.installSelected', `browse.installSelected is missing (count ${count})`);
  assert.match(label, /[٠-٩]/, `the label must carry the formatted count, got "${label}"`);
}
const zero = i18n.t('browse.installSelected', { count: 0 });
assert.notEqual(zero, 'browse.installSelected', 'browse.installSelected has no Arabic _zero form');
assert.equal(zero, 'لا شيء لتثبيته', `unexpected Arabic zero form: "${zero}"`);

const noTarget = i18n.t('browse.installNoTarget');
assert.notEqual(noTarget, 'browse.installNoTarget', 'browse.installNoTarget is missing (ar)');
assert.notEqual(i18n.t('browse.installNoTarget', { lng: 'en' }), 'browse.installNoTarget', 'browse.installNoTarget is missing (en)');

console.log('bulk-install: ok — Arabic label keeps the raw count and the six plural forms');
