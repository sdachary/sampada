import { afterEach, describe, expect, it, vi } from 'vitest';
import { sendEmail } from './email';

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('sendEmail', () => {
  it('does not claim success when email is not configured', async () => {
    const fetchMock = vi.fn();
    vi.stubGlobal('fetch', fetchMock);
    vi.spyOn(console, 'log').mockImplementation(() => {});

    const sent = await sendEmail({}, { to: 'user@example.com', subject: 'Test', text: 'Body' });

    expect(sent).toBe(false);
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it('uses the configured sender', async () => {
    const fetchMock = vi.fn(async (_url: string | URL | Request, _init?: RequestInit) =>
      new Response(null, { status: 200 }));
    vi.stubGlobal('fetch', fetchMock);

    const sent = await sendEmail(
      { RESEND_API_KEY: 'test-key', EMAIL_FROM: 'Sampada <noreply@example.com>' },
      { to: 'user@example.com', subject: 'Test', text: 'Body' },
    );

    expect(sent).toBe(true);
    const body = JSON.parse(fetchMock.mock.calls[0][1]?.body as string);
    expect(body.from).toBe('Sampada <noreply@example.com>');
  });
});
