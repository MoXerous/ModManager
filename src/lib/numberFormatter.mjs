/**
 * i18next Formatter plugin for interpolated numbers (`F-148` UI formatting).
 *
 * Context7, fetched 2026-11-30, pinned to i18next 26/27:
 *   - v26.0.0 CHANGELOG: "Remove legacy `interpolation.format` function" —
 *     the old `(value, format, lng) => ...` hook is no longer supported; the
 *     built-in Formatter is always used.
 *   - i18next.com/translation-function/formatting: a custom Formatter module
 *     registered with `.use()` and `interpolation.alwaysFormat: true` is the
 *     documented replacement for handling every interpolated value.
 *
 * Plural selection happens before interpolation, on the raw numeric `count`
 * option, so formatting the interpolated value here cannot collapse an Arabic
 * plural into `_other`. `count` is never stringified before `t()`.
 */
export function numberFormatter(formatNumber) {
  const formats = new Map();

  return {
    type: 'formatter',
    init() {},
    add(name, fc) {
      formats.set(name.toLowerCase().trim(), fc);
    },
    addCached(name, fc) {
      formats.set(name.toLowerCase().trim(), (value, lng, options) => fc(lng, options)(value));
    },
    format(value, format, lng, options) {
      if (value === null || value === undefined) return value;
      if (!format) {
        return typeof value === 'number' ? formatNumber(value) : String(value);
      }
      const custom = formats.get(format.toLowerCase().trim());
      // No translation in src/i18n uses a named `{{value, format}}` form;
      // unknown formats pass through unchanged, as i18next's built-in does.
      return custom ? custom(value, lng, options) : String(value);
    },
  };
}
