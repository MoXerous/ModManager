#!/usr/bin/env node
/**
 * Runtime check for the i18next 26/27 Formatter replacement in
 * `src/app/i18n.ts`. It uses the SAME plugin module the app uses (no second
 * implementation) and asserts that a numeric `count` still selects the
 * Arabic plural category while the interpolated digits are Arabic-Indic.
 *
 *   node scripts/check-i18n-format.mjs
 */
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createInstance } from 'i18next';
import { numberFormatter } from '../src/lib/numberFormatter.mjs';

const read = (name) =>
  JSON.parse(readFileSync(new URL(`../src/i18n/${name}.json`, import.meta.url), 'utf8'));
const ar = read('ar');
const en = read('en');

// Mirrors `formatNumber` with the 'arab' numeral preference (ar-EG locale).
const formatter = numberFormatter((value) =>
  new Intl.NumberFormat('ar-EG').format(value),
);

const i18n = createInstance();
i18n.use(formatter);
await i18n.init({
  lng: 'ar',
  fallbackLng: 'en',
  resources: { ar: { translation: ar }, en: { translation: en } },
  interpolation: { escapeValue: false, alwaysFormat: true },
});

const few = i18n.t('page.instances.count', { count: 3 });
assert.equal(few, '٣ مثيلات', `unexpected Arabic output: ${few}`);
assert.match(few, /[٠-٩]/, 'the formatted count must use Arabic-Indic digits');

// The raw number must still drive Intl.PluralRules: a pre-formatted string
// would collapse every Arabic plural into `_other`.
const one = i18n.t('page.instances.count', { count: 1 });
assert.equal(one, 'مثيل واحد', `raw count no longer selects _one: ${one}`);
const zero = i18n.t('page.instances.count', { count: 0 });
assert.equal(zero, 'لا مثيلات', `raw count no longer selects _zero: ${zero}`);

console.log('i18n format: ok — Arabic-Indic digits with a numeric count, plural intact');
