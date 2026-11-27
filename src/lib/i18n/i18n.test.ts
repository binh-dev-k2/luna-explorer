import { afterEach, describe, expect, it, vi } from 'vitest';
import { en } from './en';
import { createI18nStore } from './index.svelte';
import { vi as viDict } from './vi';

function installBrowserStubs(initialLocale?: string): {
  storage: Map<string, string>;
  docEl: { lang: string };
} {
  const storage = new Map<string, string>();
  if (initialLocale) {
    storage.set('luna.locale', initialLocale);
  }
  const docEl = { lang: '' };
  vi.stubGlobal('window', {});
  vi.stubGlobal('localStorage', {
    getItem: (k: string) => storage.get(k) ?? null,
    setItem: (k: string, v: string) => {
      storage.set(k, v);
    },
  });
  vi.stubGlobal('document', { documentElement: docEl });
  return { storage, docEl };
}

describe('i18n dictionaries', () => {
  it('keeps identical key sets across vi and en', () => {
    const viKeys = Object.keys(viDict).sort();
    const enKeys = Object.keys(en).sort();
    expect(viKeys).toEqual(enKeys);
    expect(viKeys.length).toBeGreaterThan(50);
  });
});

describe('createI18nStore', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('defaults to vi, toggles cleanly, and interpolates params', () => {
    const store = createI18nStore();
    expect(store.locale).toBe('vi');
    expect(store.intlLocale).toBe('vi-VN');
    expect(store.t('summaryItems', { count: 42 })).toBe('42 mục');
    expect(store.t('summaryDoneIn', { ms: 12.5 })).toBe('Hoàn tất trong 12.5 ms');

    store.toggleLocale();
    expect(store.locale).toBe('en');
    expect(store.intlLocale).toBe('en-US');
    expect(store.t('summaryItems', { count: 42 })).toBe('42 items');
    expect(store.t('summaryDoneIn', { ms: 12.5 })).toBe('Done in 12.5 ms');

    store.toggleLocale();
    expect(store.locale).toBe('vi');
  });

  it('reads and persists locale and documentElement.lang in browser', () => {
    const { storage, docEl } = installBrowserStubs('en');
    const store = createI18nStore();
    expect(store.locale).toBe('en');
    expect(docEl.lang).toBe('en');

    store.setLocale('vi');
    expect(storage.get('luna.locale')).toBe('vi');
    expect(docEl.lang).toBe('vi');
  });

  it('translates mapped Rust error codes and falls back cleanly in vi and en', () => {
    const store = createI18nStore();
    const codes: Array<[string, string, string, string]> = [
      ['ACCESS_DENIED', 'Không có quyền truy cập: C:\\Secret', 'Không có quyền truy cập: C:\\Secret', 'Access denied: C:\\Secret'],
      ['NOT_FOUND', 'Không tìm thấy đường dẫn: D:\\Missing', 'Không tìm thấy đường dẫn: D:\\Missing', 'Path not found: D:\\Missing'],
      ['NOT_A_DIRECTORY', 'Đường dẫn không phải là thư mục: C:\\a.txt', 'Đường dẫn không phải là thư mục: C:\\a.txt', 'Path is not a directory: C:\\a.txt'],
      ['INVALID_PATH', 'Đường dẫn không hợp lệ: ::bad', 'Đường dẫn không hợp lệ: ::bad', 'Invalid path: ::bad'],
      ['DEVICE_NOT_READY', 'Thiết bị hoặc ổ đĩa chưa sẵn sàng: E:\\', 'Thiết bị hoặc ổ đĩa chưa sẵn sàng: E:\\', 'Device or drive is not ready: E:\\'],
      ['TIMEOUT', 'Thao tác quá thời gian chờ: shell', 'Thao tác quá thời gian chờ: shell', 'Operation timed out: shell'],
      ['UNSUPPORTED', 'Chức năng chưa được hỗ trợ: copy', 'Chức năng chưa được hỗ trợ: copy', 'Operation not supported: copy'],
      ['INVALID_NAME', 'Tên không hợp lệ: con', 'Tên không hợp lệ: con', 'Invalid name: con'],
    ];

    for (const [code, message, expectedVi, expectedEn] of codes) {
      store.setLocale('vi');
      expect(store.tError({ code, message })).toBe(expectedVi);
      store.setLocale('en');
      expect(store.tError({ code, message })).toBe(expectedEn);
    }

    expect(store.tError({ code: 'ACCESS_DENIED', message: '' })).toBe('Access denied');
    expect(store.tError({ code: 'WIN32_ERROR', message: 'Win32 error 32' })).toBe('Win32 error 32');
    expect(store.tError('Custom error')).toBe('Custom error');
    expect(store.tError(null)).toBe(en.errGeneric);
  });
});
