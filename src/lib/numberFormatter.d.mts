import type { FormatterModule } from 'i18next';

/** Custom i18next Formatter module: formats interpolated numbers, no panics. */
export function numberFormatter(formatNumber: (value: number) => string): FormatterModule;
