# Privacy

Adaptive AI Runtime runs models on your computer. Your chats and files stay on your computer.

## No telemetry

The app sends no usage statistics, crash reports or analytics, and has no account. It connects
to the internet only when you do one of the things listed below.

## What the app connects to, and when

| When | Where | What is sent |
| --- | --- | --- |
| You open the backends list, or install or update a backend | `api.github.com` (the llama.cpp releases) | A normal request for the release list |
| You install a backend | `github.com`, then GitHub's download servers | A request for the archive |
| You search, browse or check models in Discover | `huggingface.co` | Your search words and filters, the model names you open |
| You check whether a remote model fits, or download one | `huggingface.co`, then Hugging Face's download servers | The file names; a part of each file is read to plan it |
| You click a link (repository, donations, model page) | Your web browser opens the page | Whatever your browser sends |

If you saved a Hugging Face token, it is sent only to `huggingface.co`, never to the download
servers it redirects to, nor to any other site.

Your chats, prompts, hardware details and file paths are never sent anywhere.

## What the app stores on your computer

| What | Where |
| --- | --- |
| Settings: chosen backend, quantization preference, local API options | The app's config folder |
| The list of model files you added, and measured speeds | The app's data folder |
| Installed llama.cpp builds and downloaded models | The app's data folder, or the folder you chose |
| Interface preferences: language, sidebar, whether you saw the first chat | The app window's local storage |
| Local API key and Hugging Face token | Your system keyring (Secret Service, Windows Credential Manager or macOS Keychain), never in a file |

The app's folders are named `com.francodelport.adaptive-ai-runtime` and, on Linux and macOS, only
your user can read them. Chats are kept only while the app is open; they are never written to disk. Uninstalling the app and deleting these folders removes everything.

## Sharing output

The `adaptive-runtime` CLI and the local API show your home folder as `~` and hide disk encryption
ids, so you can paste their output in a bug report. `--show-paths` shows the full values. The
app's own pages and logs show full paths; check them before sharing.

## The local API

The local API is off unless you start it. By default it listens only on this computer and
refuses requests from web pages. See [docs/api.md](docs/api.md).
