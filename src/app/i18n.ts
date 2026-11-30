import i18n from 'i18next';
import { initReactI18next } from 'react-i18next';

import ar from '../i18n/ar.json';
import en from '../i18n/en.json';
import { formatNumber } from '../lib/format';
import { numberFormatter } from '../lib/numberFormatter.mjs';
import { getPreferences, subscribe } from './preferences';

// i18next v26 removed `interpolation.format` entirely; v27's supported
// replacement is a Formatter module via `.use()` with `alwaysFormat: true`
// (context7: v26.0.0 CHANGELOG + translation-function/formatting, 2026-11-30).
// Call sites still pass `count` as a raw number so Intl.PluralRules picks the
// Arabic form: plural selection runs BEFORE interpolation. This plugin only
// formats the interpolated values, including a numeric `count` in the text.
void i18n.use(numberFormatter(formatNumber)).use(initReactI18next).init({
  resources: {
    en: { translation: en },
    ar: { translation: ar },
  },
  lng: getPreferences().locale,
  fallbackLng: 'en',
  interpolation: {
    escapeValue: false,
    alwaysFormat: true,
  },
});

// Locale is a preference, so changing it in Settings must re-run i18next too.
subscribe(() => {
  const locale = getPreferences().locale;
  if (i18n.language !== locale) void i18n.changeLanguage(locale);
});

/** For code outside the React tree (formatting, logging). Components use `useTranslation`. */
export const t = i18n.t.bind(i18n);

export default i18n;