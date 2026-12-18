// One embedding interface, two free backends (task 318).
// Tunnel first: the fine-tuned finance model on oradev (task 270, premium-gated,
// CF Access aware). If it is down or slow, Workers AI's bge-small — same 384-d
// contract, inside the 10k neurons/day free tier — answers instead. No paid
// embedding API, no queue, no GPU at query time.

const DIMENSION = 384;
const TUNNEL_TIMEOUT_MS = 800;
const AI_MODEL = '@cf/baai/bge-small-en-v1.5';
const TUNNEL_BATCH = 32; // narad's EmbedRequest caps texts at 32.

type AiBinding = { run: (model: string, inputs: unknown) => Promise<unknown> };

export type EmbedEnv = {
  EMBED_TUNNEL_URL?: string;
  EMBED_CLIENT_ID?: string;
  EMBED_CLIENT_SECRET?: string;
  AI?: AiBinding;
};

export type EmbedResult = {
  vectors: number[][];
  source: 'tunnel' | 'workers-ai';
  model: string;
};

function isVector(v: unknown): v is number[] {
  return Array.isArray(v) && v.length === DIMENSION
    && v.every((n) => typeof n === 'number' && Number.isFinite(n));
}

/** A structured event a grep/Gatus query can find. Never logs tokens. */
function fallback(reason: string): void {
  console.warn(JSON.stringify({ event: 'embed_fallback', reason, model: AI_MODEL }));
}

async function viaTunnel(env: EmbedEnv, texts: string[]): Promise<number[][] | null> {
  if (!env.EMBED_TUNNEL_URL) return null;
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), TUNNEL_TIMEOUT_MS);
  try {
    const headers: Record<string, string> = { 'content-type': 'application/json' };
    if (env.EMBED_CLIENT_ID) headers['CF-Access-Client-Id'] = env.EMBED_CLIENT_ID;
    if (env.EMBED_CLIENT_SECRET) headers['CF-Access-Client-Secret'] = env.EMBED_CLIENT_SECRET;
    const res = await fetch(env.EMBED_TUNNEL_URL, {
      method: 'POST', headers, body: JSON.stringify({ texts }), signal: controller.signal,
    });
    if (!res.ok) { fallback(`tunnel_http_${res.status}`); return null; }
    const body = await res.json() as { embeddings?: unknown; dimension?: number };
    if (body.dimension !== DIMENSION || !Array.isArray(body.embeddings)
      || body.embeddings.length !== texts.length || !body.embeddings.every(isVector)) {
      fallback('tunnel_contract');
      return null;
    }
    return body.embeddings;
  } catch (e) {
    fallback(`tunnel_error:${(e as Error).message}`);
    return null;
  } finally {
    clearTimeout(timer);
  }
}

async function viaWorkersAi(env: EmbedEnv, texts: string[]): Promise<number[][]> {
  if (!env.AI) throw new Error('no embed backend: tunnel URL absent and AI binding missing');
  const out = await env.AI.run(AI_MODEL, { text: texts });
  const body = out as { data?: unknown; result?: unknown };
  const vectors = body.data ?? body.result;
  if (!Array.isArray(vectors) || vectors.length !== texts.length || !vectors.every(isVector)) {
    throw new Error('Workers AI returned an unexpected embedding shape');
  }
  return vectors;
}

export async function embedTexts(env: EmbedEnv, texts: string[]): Promise<EmbedResult> {
  if (texts.length === 0) return { vectors: [], source: 'workers-ai', model: AI_MODEL };
  let fromTunnel = 0;
  const all: number[][] = [];
  for (let i = 0; i < texts.length; i += TUNNEL_BATCH) {
    const chunk = texts.slice(i, i + TUNNEL_BATCH);
    const tunnel = await viaTunnel(env, chunk);
    if (tunnel) { all.push(...tunnel); fromTunnel += chunk.length; continue; }
    all.push(...await viaWorkersAi(env, chunk));
  }
  const chunks = Math.ceil(texts.length / TUNNEL_BATCH);
  return {
    vectors: all,
    source: fromTunnel === chunks ? 'tunnel' : 'workers-ai',
    model: fromTunnel === chunks ? 'finance-embeddings-v1' : AI_MODEL,
  };
}
