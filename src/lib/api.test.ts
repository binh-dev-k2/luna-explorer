import { describe, expect, it } from 'vitest';
import { extractErrorMessage, parseAppError } from './api';

describe('parseAppError and extractErrorMessage', () => {
  it('parses string errors with UNKNOWN code', () => {
    expect(parseAppError('Permission denied')).toEqual({
      code: 'UNKNOWN',
      message: 'Permission denied',
    });
    expect(extractErrorMessage('Permission denied')).toBe('Permission denied');
  });

  it('parses structured Rust AppError payloads and Error instances', () => {
    expect(
      parseAppError({ code: 'ACCESS_DENIED', message: 'Không có quyền truy cập: C:\\Secret' }),
    ).toEqual({
      code: 'ACCESS_DENIED',
      message: 'Không có quyền truy cập: C:\\Secret',
    });
    expect(parseAppError(new Error('Disk disconnected'))).toEqual({
      code: 'UNKNOWN',
      message: 'Disk disconnected',
    });
  });

  it('falls back cleanly for missing message or non-object errors', () => {
    const parsedNull = parseAppError(null);
    expect(parsedNull.code).toBe('UNKNOWN');
    expect(parsedNull.message.length).toBeGreaterThan(0);

    const parsedEmptyMsg = parseAppError({ code: 'TIMEOUT', message: '' });
    expect(parsedEmptyMsg.code).toBe('TIMEOUT');
    expect(parsedEmptyMsg.message).toBe(extractErrorMessage({}));
  });
});
