import { describe, expect, it } from 'vitest';
import { compactBreadcrumbs } from './breadcrumbs';
import { splitBreadcrumbs } from './format';

const fixedMeasure = (s: string) => s.length * 8;
const VS_PATH =
  'C:\\Program Files (x86)\\Microsoft Visual Studio\\2022\\BuildTools\\Common7\\IDE\\CommonExtensions\\Microsoft\\CMake\\CMake\\share\\cmake-3.31\\Help\\variable';

describe('compactBreadcrumbs', () => {
  it('handles empty, single-segment, and two-segment paths without collapsing', () => {
    expect(compactBreadcrumbs([], 240, { measureLabel: fixedMeasure })).toEqual({
      root: null,
      hidden: [],
      tail: [],
    });

    const driveOnly = splitBreadcrumbs('C:\\');
    expect(compactBreadcrumbs(driveOnly, 120, { measureLabel: fixedMeasure })).toEqual({
      root: driveOnly[0],
      hidden: [],
      tail: [],
    });

    const two = splitBreadcrumbs('C:\\Windows');
    expect(compactBreadcrumbs(two, 60, { measureLabel: fixedMeasure })).toEqual({
      root: two[0],
      hidden: [],
      tail: [two[1]],
    });
  });

  it('keeps the full path when width is sufficient', () => {
    const crumbs = splitBreadcrumbs(VS_PATH);
    const res = compactBreadcrumbs(crumbs, 1800, { measureLabel: fixedMeasure });
    expect(res.root?.label).toBe('C:');
    expect(res.hidden).toEqual([]);
    expect(res.tail.map((c) => c.label)).toEqual(crumbs.slice(1).map((c) => c.label));
  });

  it('collapses older middle folders on medium width while keeping root and trailing folders', () => {
    const crumbs = splitBreadcrumbs(VS_PATH);
    const res = compactBreadcrumbs(crumbs, 460, { measureLabel: fixedMeasure });
    expect(res.root?.label).toBe('C:');
    expect(res.hidden.length).toBeGreaterThan(0);
    expect(res.tail.length).toBeGreaterThanOrEqual(2);
    expect(res.tail.at(-1)?.label).toBe('variable');
    expect([res.root!.label, ...res.hidden.map((c) => c.label), ...res.tail.map((c) => c.label)]).toEqual(
      crumbs.map((c) => c.label),
    );
  });

  it('keeps root and only the final folder on narrow width', () => {
    const crumbs = splitBreadcrumbs(VS_PATH);
    const res = compactBreadcrumbs(crumbs, 210, { measureLabel: fixedMeasure });
    expect(res.root?.label).toBe('C:');
    expect(res.hidden.map((c) => c.label)).toEqual(crumbs.slice(1, -1).map((c) => c.label));
    expect(res.tail.map((c) => c.label)).toEqual(['variable']);
  });

  it('moves root into hidden on ultra-narrow width to preserve space for the final folder', () => {
    const crumbs = splitBreadcrumbs(VS_PATH);
    const res = compactBreadcrumbs(crumbs, 110, { measureLabel: fixedMeasure });
    expect(res.root).toBeNull();
    expect(res.hidden.map((c) => c.label)).toEqual(crumbs.slice(0, -1).map((c) => c.label));
    expect(res.tail.map((c) => c.label)).toEqual(['variable']);
  });

  it('preserves UNC root share when collapsing deep UNC paths', () => {
    const crumbs = splitBreadcrumbs('\\\\server\\share\\team\\projects\\2026\\luna\\releases');
    const res = compactBreadcrumbs(crumbs, 340, { measureLabel: fixedMeasure });
    expect(res.root?.label).toBe('\\\\server\\share');
    expect(res.hidden.map((c) => c.label)).toEqual(['team', 'projects', '2026']);
    expect(res.tail.map((c) => c.label)).toEqual(['luna', 'releases']);
  });
});
