
export async function postRequest(url, headersJson, body) {
  try {
    const res = await fetch(url, {
      method: 'POST',
      headers: JSON.parse(headersJson),
      body,
      signal: AbortSignal.timeout(10000),
    });
    const text = await res.text();
    return JSON.stringify({ ok: res.ok, status: res.status, text });
  } catch (e) {
    return JSON.stringify({ ok: false, status: 0, text: '', error: String(e) });
  }
}
