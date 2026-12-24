# Runtime-Switchable AI Provider Configuration

Sampada lets each user switch their AI provider (OpenAI, Gemini, Grok,
OpenRouter) **at runtime** through per-user `settings` rows in D1 — no redeploy
required. The implementation lives in the Cloudflare Worker:

- `worker/src/routes/ai_settings.rs` — the `/api/v1/ai_settings` router
- `worker/src/routes/comms.rs` — `aiResponse`, the job that calls the provider
- `frontend/src/pages/Settings.jsx` — the **AI Assistant** card

## The four `settings` keys (per user)

| Setting key   | Purpose                                                        | Fallback |
|---------------|----------------------------------------------------------------|----------|
| `ai_provider` | Which preset to use (`openai`, `gemini`, `grok`, `openrouter`). | — (required to enable AI) |
| `ai_api_key`  | The provider API key for the chosen preset.                    | — (required to enable AI) |
| `ai_uri`      | Base URI for the OpenAI-compatible endpoint.                   | The preset's URI |
| `ai_model`    | Model name to request.                                         | The preset's model |

The Worker has **no environment-variable fallback** — keys live only in D1,
per user. There is no shared server-side token.

## Provider presets

`PRESETS` in `worker/src/routes/ai_settings.rs` (mirrored as `AI_PRESETS` in
`worker/src/routes/comms.rs`):

| Preset       | URI                                                          | Default model        |
|--------------|--------------------------------------------------------------|----------------------|
| `openai`     | `https://api.openai.com/v1`                                 | `gpt-4o-mini`        |
| `gemini`     | `https://generativelanguage.googleapis.com/v1beta/openai/`  | `gemini-1.5-flash`   |
| `grok`       | `https://api.x.ai/v1`                                       | `grok-beta`          |
| `openrouter` | `https://openrouter.ai/api/v1`                              | `openai/gpt-4o-mini` |

Setting `ai_uri` / `ai_model` explicitly overrides the preset defaults, so any
OpenAI-compatible endpoint (a local Ollama server, for example) works.

## How AI is enabled/disabled

The assistant is **off by default**. `configuredFor()` in
`worker/src/routes/ai_settings.rs` reports `configured: true` only when all of:

- `ai_provider` is present, **and**
- `ai_api_key` is present, **and**
- `ai_uri` resolves (preset or override), **and**
- `ai_model` resolves (preset or override).

If the assistant is not configured, `aiResponse` writes a setup message into the
conversation instead of calling a provider. `GET /api/v1/ai_settings` returns
`provider`, `configured`, `key_present`, `model` and the preset list.

## Switching providers at runtime (no deploy)

### Via the API

```bash
# Switch to Gemini with an API key
curl -X PUT /api/v1/ai_settings \
  -H 'Content-Type: application/json' \
  -d '{"provider":"gemini","api_key":"<KEY>","model":"gemini-1.5-flash"}'

# Clear all AI settings (disables AI)
curl -X DELETE /api/v1/ai_settings
```

`PUT` requires a `provider` from the preset list (otherwise `422`) and writes
`ai_provider`, `ai_uri` and `ai_model`, replacing `ai_api_key` only when an
`api_key` is supplied.

### Via the Settings UI

The **AI Assistant** card in Settings writes the same keys through
`PUT /api/v1/ai_settings`. The router reads the settings on every request, so a
provider change takes effect on the next AI call — no restart or deploy.

## How a reply is generated

`POST /api/v1/conversations/:id/messages` stores the user's message and enqueues
an `ai_response` job. The job:

1. Loads the latest `user` message for the conversation.
2. Loads the four settings keys for the conversation's user.
3. `POST {ai_uri}/chat/completions` with the resolved model, a system prompt,
   `temperature: 0.3`, `max_tokens: 1024` and a 30-second timeout.
4. Stores the assistant reply as a `messages` row.

The SPA polls the message list while a reply is pending. Failures are logged
and answered with a generic retry message rather than surfacing provider
errors.
