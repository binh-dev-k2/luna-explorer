import { parseAppError } from '../api';
import { en } from './en';
import { vi, type TranslationKey, type Translations } from './vi';

export type Locale = 'vi' | 'en';

const LOCALE_STORAGE_KEY = 'luna.locale';
const DICTIONARIES: Readonly<Record<Locale, Translations>> = { vi, en };

const ERROR_CODE_KEYS: Readonly<Record<string, TranslationKey>> = {
  ACCESS_DENIED: 'errAccessDenied',
  NOT_FOUND: 'errNotFound',
  NOT_A_DIRECTORY: 'errNotADirectory',
  INVALID_PATH: 'errInvalidPath',
  DEVICE_NOT_READY: 'errDeviceNotReady',
  TIMEOUT: 'errTimeout',
  UNSUPPORTED: 'errUnsupported',
  INVALID_NAME: 'errInvalidName',
  ALREADY_EXISTS: 'errAlreadyExists',
};

function readLocalePref(): Locale {
  if (typeof window === 'undefined' || typeof localStorage === 'undefined') {
    return 'vi';
  }
  try {
    return localStorage.getItem(LOCALE_STORAGE_KEY) === 'en' ? 'en' : 'vi';
  } catch {
    return 'vi';
  }
}

function persistLocalePref(next: Locale): void {
  if (typeof window === 'undefined' || typeof localStorage === 'undefined') {
    return;
  }
  try {
    localStorage.setItem(LOCALE_STORAGE_KEY, next);
  } catch {
    // Ignore storage failures in restricted environments.
  }
}

function syncDocumentLang(next: Locale): void {
  if (typeof document !== 'undefined' && document.documentElement) {
    document.documentElement.lang = next;
  }
}

function interpolate(
  template: string,
  params?: Record<string, string | number>,
): string {
  if (!params) {
    return template;
  }
  return template.replace(/\{(\w+)\}/g, (match, token: string) =>
    Object.prototype.hasOwnProperty.call(params, token) ? String(params[token]) : match,
  );
}

function extractTarget(message: string): string {
  const idx = message.indexOf(': ');
  if (idx < 0) {
    return '';
  }
  return message.slice(idx + 2).trim();
}

function hasExplicitMessage(err: unknown): boolean {
  if (typeof err === 'string') {
    return err.length > 0;
  }
  if (err && typeof err === 'object') {
    const msg = (err as Record<string, unknown>).message;
    return typeof msg === 'string' && msg.length > 0;
  }
  return false;
}

function resolveErrorMessage(
  err: unknown,
  translate: (key: TranslationKey, params?: Record<string, string | number>) => string,
): string {
  const parsed = parseAppError(err);
  const key = ERROR_CODE_KEYS[parsed.code];
  if (key) {
    const target = extractTarget(parsed.message);
    return target
      ? translate(key, { target })
      : translate(key, { target: '' }).replace(/:\s*$/, '');
  }
  return hasExplicitMessage(err) ? parsed.message : translate('errGeneric');
}

export function createI18nStore() {
  const initialLocale = readLocalePref();
  syncDocumentLang(initialLocale);
  let locale = $state<Locale>(initialLocale);
  const intlLocale = $derived<'vi-VN' | 'en-US'>(locale === 'en' ? 'en-US' : 'vi-VN');

  function setLocale(next: Locale): void {
    locale = next;
    persistLocalePref(next);
    syncDocumentLang(next);
  }

  function translate(
    key: TranslationKey,
    params?: Record<string, string | number>,
  ): string {
    return interpolate(DICTIONARIES[locale][key], params);
  }

  return {
    get locale(): Locale {
      return locale;
    },
    get intlLocale(): 'vi-VN' | 'en-US' {
      return intlLocale;
    },
    setLocale,
    toggleLocale(): void {
      setLocale(locale === 'vi' ? 'en' : 'vi');
    },
    t: translate,
    tError: (err: unknown): string => resolveErrorMessage(err, translate),
  };
}

export type I18nStore = ReturnType<typeof createI18nStore>;
