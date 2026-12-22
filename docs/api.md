# Local API

Adaptive AI Runtime can serve your models over HTTP, so other apps can use them.
Chat follows the OpenAI API, so existing OpenAI clients work by changing the base URL.
The `/v1/runtime/*` endpoints expose what only this runtime knows: your hardware and the plan
it would use to run a model.

llama-server stays internal: it listens on 127.0.0.1 on a random port, and every request goes
through this API.

## Starting the server

From the command line:

```sh
adaptive-runtime serve                    # http://127.0.0.1:8765/v1
adaptive-runtime serve --port 9000 --cors-origin http://localhost:3000
ADAPTIVE_RUNTIME_API_KEY=secret adaptive-runtime serve --host 0.0.0.0
pass show local-api | adaptive-runtime serve --host 0.0.0.0 --api-key-stdin
adaptive-runtime serve --host 0.0.0.0 --saved-api-key   # the key saved in the app
```

The key comes from `ADAPTIVE_RUNTIME_API_KEY`, the first line of stdin (`--api-key-stdin`) or the
app's keyring entry (`--saved-api-key`). It is never taken as an argument, which every user on the
machine can see in the process list: `--api-key <value>` is refused with an error.

Or in the app: **Settings → Local API**. The app always listens on 127.0.0.1.
The app keeps its API key in the system keyring (Secret Service on Linux, Credential Manager on
Windows, Keychain on macOS), never in `settings.json`. A key written there by an earlier version is
moved into the keyring when the app starts. Without a working keyring the app refuses to store a
key and keeps the API off rather than running it unprotected.

Only one process manages llama-server at a time. While the app's API is on, or the app has a
model loaded, `serve` fails with a message naming the other process, and the other way round.

## Models

The API serves the `.gguf` files in the app's models folder plus the files you register:

```sh
adaptive-runtime models add ~/Downloads/Qwen_Qwen3-4B-Instruct-2507-Q4_K_M.gguf
adaptive-runtime models list
```

The models folder is `models` inside the app's data directory
(`~/.local/share/com.francodelport.adaptive-ai-runtime/models` on Linux).
Ids come from the file name, lowercased: `Qwen_Qwen3-4B-Instruct-2507-Q4_K_M.gguf` becomes
`qwen_qwen3-4b-instruct-2507-q4_k_m`. A registered file keeps its id.

## Security

- The default address is 127.0.0.1, reachable only from this computer.
- Any other address requires an API key; without one the server refuses to start.
- When a key is set, every request must send `Authorization: Bearer <key>`.
- CORS is off unless you allow origins with `--cors-origin`.
- The `Host` header must name this computer (`localhost`, `127.0.0.1`, `[::1]`) or the address the
  API listens on; otherwise the request gets 403 `invalid_host`. This blocks DNS rebinding, where a
  web page points its own domain at 127.0.0.1. Listening on every interface (`0.0.0.0`) with a key
  accepts any name, since the key protects it.
- Requests that carry an `Origin` header, which browsers add to cross-site requests, are refused
  with 403 `origin_not_allowed` unless that origin was allowed with `--cors-origin`.
- Every POST must send `Content-Type: application/json` (415 `json_required` otherwise), so a web
  page cannot trigger a load, unload or chat with a form or a text/plain request.
- Request bodies are limited to 2 MB. No endpoint takes a file path: models are named by id.
- Responses show your home folder as `~` and hide disk encryption ids. Start the server with
  `--show-paths` for full paths; error messages always hide the home folder.
- llama-server, which the API starts behind it, requires a random key created for each launch,
  so web pages cannot reach it directly on its own port.

## Timeouts

The API stops waiting on clients that are too slow, so a stalled program cannot hold connections
open. These are the defaults (`Timeouts` in `ServerConfig`):

| Limit | Default | What happens |
| --- | --- | --- |
| Idle connection | 60 s | A connection with no request in progress, including one that never sends anything, is closed. Loading a model or streaming an answer does not count as idle. |
| Request headers | 10 s | Headers must arrive complete within this time from their first byte; otherwise the connection is closed. |
| Request body | 30 s | The body (at most 2 MB) must arrive within this time; otherwise 408 `body_timeout`. |
| Response start | 30 min | The response must begin within this time; otherwise 408. Loads wait for the model (up to the app's 10-minute health timeout by default), and a non-streamed chat waits for the whole answer, hence the long limit. A streamed answer is never cut once it starts. |

## Endpoints

| Method | Path | Purpose |
|---|---|---|
| GET | `/v1/models` | Available models (OpenAI format) |
| POST | `/v1/chat/completions` | Chat, streaming or not (OpenAI format) |
| GET | `/v1/runtime/hardware` | Detected CPU, memory, GPUs, disks and power mode |
| GET | `/v1/runtime/plan?model=<id>&context=<n>` | How the model would run; `context` is optional |
| POST | `/v1/runtime/load` | Load `{"model": "<id>", "context": <n>}`; `context` is optional |
| POST | `/v1/runtime/unload` | Stop the loaded model; send an empty JSON object `{}` |
| GET | `/v1/runtime/status` | State, loaded model, its plan and the backend |

The plan's `tiers` give the weights kept in VRAM, RAM and disk, the bytes each one reads per token
and its measured speed. With a speed estimate, `usability` says what it means in practice. A `runsFromDisk` plan can be loaded, but may be very slow; see
[placement.md](placement.md).

One model runs at a time. A chat request for a model that is not loaded loads it first with its
recommended plan, which can take a while for large models. A model whose plan does not fit in
memory is refused with `422` and the plan, whose `reasons` explain why. `GET /v1/runtime/plan`
always returns the plan, including one that does not fit.

Errors use OpenAI's format:

```json
{"error": {"message": "The model 'nope' does not exist. GET /v1/models lists the available ones.",
           "type": "invalid_request_error", "param": null, "code": "model_not_found"}}
```

Codes: `invalid_api_key` (401), `model_not_found` (404), `missing_model` and `invalid_json` (400),
`model_does_not_fit` (422), `llama_server_error` (502), `locked` (503).

## curl

```sh
BASE=http://127.0.0.1:8765/v1
MODEL=qwen_qwen3-4b-instruct-2507-q4_k_m

curl $BASE/models
curl $BASE/runtime/hardware
curl "$BASE/runtime/plan?model=$MODEL&context=8192"

curl $BASE/chat/completions -H 'Content-Type: application/json' -d '{
  "model": "'$MODEL'",
  "messages": [{"role": "user", "content": "In one sentence, what is a GGUF file?"}],
  "max_tokens": 60
}'

# Streaming (server-sent events)
curl -N $BASE/chat/completions -H 'Content-Type: application/json' -d '{
  "model": "'$MODEL'", "stream": true,
  "messages": [{"role": "user", "content": "Count from 1 to 5."}]
}'

curl -X POST $BASE/runtime/load -H 'Content-Type: application/json' -d '{"model": "'$MODEL'", "context": 8192}'
curl -X POST $BASE/runtime/unload -H 'Content-Type: application/json' -d '{}'
curl $BASE/runtime/status
```

With a key, add `-H "Authorization: Bearer $KEY"` to each request.

## OpenAI Python SDK

```python
from openai import OpenAI

# Any non-empty key works when the server has none
client = OpenAI(base_url="http://127.0.0.1:8765/v1", api_key="not-needed")

print([m.id for m in client.models.list()])

model = "qwen_qwen3-4b-instruct-2507-q4_k_m"
reply = client.chat.completions.create(
    model=model,
    messages=[{"role": "user", "content": "Name three planets, comma separated."}],
    max_tokens=30,
)
print(reply.choices[0].message.content)

for chunk in client.chat.completions.create(
    model=model,
    messages=[{"role": "user", "content": "Say hello in Spanish, briefly."}],
    stream=True,
):
    if chunk.choices and chunk.choices[0].delta.content:
        print(chunk.choices[0].delta.content, end="", flush=True)
```

Runtime endpoints are not part of the SDK; call them with any HTTP client.
