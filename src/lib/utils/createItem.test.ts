import { describe, expect, it } from 'vitest';
import {
  composeNewItemName,
  FILE_FORMAT_PRESETS,
  hasNameCollision,
  QUICK_FILE_FORMATS,
  suggestUniqueBaseName,
} from './createItem';

describe('createItem helpers', () => {
  it('composes folder and file names without double extensions', () => {
    expect(composeNewItemName('folder', '  src  ', '.txt')).toBe('src');
    expect(composeNewItemName('file', '  ', '.txt')).toBe('');
    expect(composeNewItemName('file', 'notes', '.txt')).toBe('notes.txt');
    expect(composeNewItemName('file', 'NOTES.TXT', '.txt')).toBe('NOTES.TXT');
    expect(composeNewItemName('file', '.env', '')).toBe('.env');
    expect(composeNewItemName('file', 'config.local', '')).toBe('config.local');
  });

  it('detects collisions case-insensitively and suggests unique suffixes', () => {
    const existing = ['Notes.txt', 'Notes (2).txt', 'docs'];
    expect(hasNameCollision('notes.txt', existing)).toBe(true);
    expect(hasNameCollision('DOCS', existing)).toBe(true);
    expect(hasNameCollision('other.txt', existing)).toBe(false);

    expect(suggestUniqueBaseName('file', 'Notes', '.txt', existing)).toBe('Notes (3)');
    expect(suggestUniqueBaseName('folder', 'docs', '', existing)).toBe('docs (2)');
    expect(suggestUniqueBaseName('file', 'readme', '.md', existing)).toBe('readme');
  });

  it('exposes quick presets and a custom empty extension entry', () => {
    expect(QUICK_FILE_FORMATS).toHaveLength(6);
    expect(FILE_FORMAT_PRESETS.some((p) => p.ext === '')).toBe(true);
  });
});
