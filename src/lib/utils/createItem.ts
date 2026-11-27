export type CreateItemMode = 'folder' | 'file';

export interface FileFormatPreset {
  ext: string;
  label: string;
  quick?: boolean;
}

export const FILE_FORMAT_PRESETS: readonly FileFormatPreset[] = [
  { ext: '.txt', label: 'Text (.txt)', quick: true },
  { ext: '.md', label: 'Markdown (.md)', quick: true },
  { ext: '.json', label: 'JSON (.json)', quick: true },
  { ext: '.html', label: 'HTML (.html)', quick: true },
  { ext: '.css', label: 'CSS (.css)' },
  { ext: '.js', label: 'JavaScript (.js)', quick: true },
  { ext: '.ts', label: 'TypeScript (.ts)' },
  { ext: '.py', label: 'Python (.py)', quick: true },
  { ext: '.csv', label: 'CSV (.csv)' },
  { ext: '.xml', label: 'XML (.xml)' },
  { ext: '.yaml', label: 'YAML (.yaml)' },
  { ext: '.sql', label: 'SQL (.sql)' },
  { ext: '.sh', label: 'Shell (.sh)' },
  { ext: '.bat', label: 'Batch (.bat)' },
  { ext: '', label: '' },
];

export const QUICK_FILE_FORMATS: readonly FileFormatPreset[] = FILE_FORMAT_PRESETS.filter(
  (preset) => preset.quick,
);

/** Builds the final item name, appending `selectedExt` in file mode unless already present or custom. */
export function composeNewItemName(
  mode: CreateItemMode,
  rawName: string,
  selectedExt: string,
): string {
  const trimmed = rawName.trim();
  if (!trimmed) {
    return '';
  }
  if (mode === 'folder' || !selectedExt) {
    return trimmed;
  }
  const ext = selectedExt.startsWith('.') ? selectedExt : `.${selectedExt}`;
  return trimmed.toLowerCase().endsWith(ext.toLowerCase()) ? trimmed : `${trimmed}${ext}`;
}

/** Case-insensitive duplicate check matching Windows filesystem semantics. */
export function hasNameCollision(finalName: string, existingNames: readonly string[]): boolean {
  const key = finalName.trim().toLowerCase();
  if (!key) {
    return false;
  }
  return existingNames.some((existing) => existing.toLowerCase() === key);
}

/** Suggests a non-colliding default base name (`Name`, `Name (2)`, ...) for a directory or file. */
export function suggestUniqueBaseName(
  mode: CreateItemMode,
  baseName: string,
  selectedExt: string,
  existingNames: readonly string[],
): string {
  if (!hasNameCollision(composeNewItemName(mode, baseName, selectedExt), existingNames)) {
    return baseName;
  }
  for (let suffix = 2; suffix <= existingNames.length + 2; suffix += 1) {
    const candidate = `${baseName} (${suffix})`;
    if (!hasNameCollision(composeNewItemName(mode, candidate, selectedExt), existingNames)) {
      return candidate;
    }
  }
  return `${baseName} (${existingNames.length + 3})`;
}
