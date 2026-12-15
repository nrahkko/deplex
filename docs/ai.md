# AI: search by meaning

Deplex can find films and series from a description — *“the film about a lonely robot”*, *“northern lights in
Lapland”* — also when no word of the title matches. The results appear under **By meaning** on the search page,
after the ordinary results.

**AI is optional at every level, and never added by itself:**

| Level | How |
|---|---|
| **Server** | Not installed by default — not on new installs, not on updates. The installer asks once on a first install (default *no*). Add or remove it any time with `--ai on` / `--ai off`. |
| **Removal** | `--ai off` removes the model server and the model, and Deplex deletes all its AI data from its database the next time it starts. Search works as before. |
| **Administrator** | Administration → Server settings → AI: search by meaning on or off for everyone, the state of the model and the index, and the commands to add or remove it. |
| **Profile** | Settings → Privacy: each profile can turn AI off for itself. |

When AI is off at any level, Deplex shows nothing about it (except the add instructions to the administrator).

## What it adds

- **deplex-ai**: [llama.cpp](https://github.com/ggml-org/llama.cpp)'s server (MIT licence, about 0.9 GB), on an internal
  network with **no route to the internet**. Only the Deplex core talks to it.
- **The search model** [bge-m3](https://huggingface.co/BAAI/bge-m3) (MIT licence, multilingual, about 0.6 GB), downloaded
  once from Hugging Face at a fixed revision and checked against its SHA-256 by the small `deplex-ai-malli` step.
- Memory use is about 200–700 MB; the server uses at most 2 CPU cores.
- The core builds a search index of the films and series in your shared libraries (title, year, genres, the start of
  the description and a few people). Private libraries are not indexed. Unchanged titles are not sent to the model
  again. The first index takes time: on a small server (two cores) about 15–30 minutes per thousand titles. Search
  works for the titles already indexed while it runs, and the model server gives way to Jellyfin and the core when
  the processor is busy. New titles are added every 15 minutes or when the administrator presses *Update now*.

## Privacy

- Everything stays on your server: the model has no internet access, and nothing is sent to an outside service.
- The model gets only the text of a search and the descriptions of titles — never names of profiles, accounts,
  watch history or addresses.
- Results are fetched with the profile's own permissions, so age limits and library access apply exactly as in
  ordinary search: a kids' profile never sees a result it could not see otherwise.

## Adding AI

**Installer (macOS, Linux):**

```sh
curl -fsSL https://github.com/nrahkko/deplex/releases/latest/download/install.sh | sh -s -- --ai on
```

**Windows (PowerShell):** run the installer with `-AI on`.

Administration → Server settings → AI shows the exact command for your installation (same version and folder).

**Docker Compose or Portainer:** add `compose.ai.yaml` from the release to the stack (Compose: `-f compose.ai.yaml` or
`COMPOSE_FILE`; Portainer: *Additional paths*) and update the stack.

## If the model download fails

The model is downloaded from `huggingface.co`. If the server cannot reach it (a firewall, a proxy, no internet),
Deplex still starts normally, and Administration → Server settings → AI shows the reason and the command to try
again. You can also see it with `docker logs deplex-ai-malli`.

## Removing AI

```sh
curl -fsSL https://github.com/nrahkko/deplex/releases/latest/download/install.sh | sh -s -- --ai off
```

(Windows: `-AI off`.) The installer removes `compose.ai.yaml` from the stack, the containers and the volume
`deplex-ai-models`; Deplex deletes the search index from its database when it starts.

**Docker Compose or Portainer:** remove `compose.ai.yaml` from the stack, update it, and delete the volume:
`docker volume rm deplex_deplex-ai-models`.

## Your own model server

Any server with an OpenAI-compatible `/v1/embeddings` endpoint works (llama.cpp, Ollama, LM Studio, vLLM). Set in the
`deplex` service:

| Variable | |
|---|---|
| `DEPLEX_AI_URL` | Address of the server, e.g. `http://192.168.1.20:11434` (Ollama). Without it Deplex has no AI. |
| `DEPLEX_AI_MODEL` | Model name sent with each request and stored with the index (default `bge-m3`). Changing it rebuilds the index. |
| `DEPLEX_AI_INDEX_S` | Seconds between index updates (default 900). |

Use a multilingual embedding model if your library has titles in several languages. A model on another computer
gets the search texts and title descriptions, so keep it in your own network.

## Coming next

Answers and conversations about a film with a language model (local, or a cloud service you choose, with clear
warnings) will build on this, with the same on/off choices.
