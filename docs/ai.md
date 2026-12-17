# AI: search by meaning and a language model

Deplex can find films and series from a description — *“the film about a lonely robot”*, *“northern lights in
Lapland”* — also when no word of the title matches. The results appear under **By meaning** on the search page,
after the ordinary results.

**AI is optional at every level, and never added by itself:**

| Level | How |
|---|---|
| **Server** | Not installed by default — not on new installs, not on updates. The installer asks once on a first install (default *no*). Add or remove it any time with `--ai on` / `--ai off`. |
| **Removal** | `--ai off` removes the model server and the model, and Deplex deletes all its AI data from its database the next time it starts. Search works as before. |
| **Administrator** | Administration → Server settings → AI: search by meaning on or off for everyone, the state of the model and the index, and the commands to add or remove it. |
| **Profile** | Settings → Recommendations and privacy: each profile can turn AI off for itself. |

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

## Language model: background on titles and tips (0.39.0)

With a language model, profiles can ask about a title and get tips on what to watch from their own library:

- **Background on titles** (title page): *Tell me the background* gives a short, spoiler-free background (production,
  reception, what kind of experience it is), and a profile can ask its own question about the title.
- **What should I watch?** (search page): the profile says how it feels (*“something light for the whole family”*)
  and gets up to five titles **from its own library** with a reason for each. Deplex only accepts titles it offered
  the model, fetched as the profile itself, so age limits and library access apply. With search by meaning added,
  the candidates are the titles closest to the wish; otherwise a random set of unwatched titles.

Deplex does **not** include a language model. The administrator gives the address of a server that speaks the
OpenAI chat API (`/v1/chat/completions`): [Ollama](https://ollama.com) or LM Studio in your own network, or a cloud
service. A small local model (for example `llama3.1:8b` or `qwen2.5:7b` in Ollama) is enough; on a small server
without a GPU an answer can take a minute.

The address can be the server's base (`http://ollama:11434`), its `/v1` path or the full chat address; Open WebUI,
for example, takes `https://your-open-webui/api/chat/completions` with an API key from its account settings.
Models that think before answering (DeepSeek R1 and V4 Pro, Qwen3, gpt-oss, OpenAI's o-series and gpt-5) work from
0.40.2: the thinking is left out of the answer, and they take longer. A model that does not think is faster and
cheaper for these short answers.

**Optional at every level:**

| Level | How |
|---|---|
| **Server** | Nothing until the administrator sets an address (Administration → Server settings → AI → Language model). *Remove language model* deletes the address, the key and every profile’s choices and consents. |
| **Capabilities** | The administrator allows *background on titles* and *tips* separately. |
| **Children** | Off for child profiles unless the administrator allows them. Answers are not filtered for children; tips only offer titles the child profile may see. |
| **Profile** | Settings → Recommendations and privacy: each profile turns *background on titles* and *tips* off for itself. |

**Your own network or the cloud.** Deplex classifies the address: `localhost`, a container name, `*.local`,
`*.lan`, `*.home.arpa`, private addresses (10/8, 172.16/12, 192.168/16, 100.64/10 and the IPv6 equivalents) are
your own network; everything else is a **cloud service**. For a cloud service:

1. The address must use `https://`, and the administrator sees a warning naming the service and must confirm it.
2. Each profile sees where messages go and must accept the service before its first message. A profile can withdraw
   its consent under Settings → Recommendations and privacy. A different service needs new confirmation and consent.

**What is sent:** the title’s name, year, genres, studios, people, age rating and description, and the question;
for tips also the wish, the names of the profile’s recently watched titles and favourites, and the candidate titles.
Never the profile, account or e-mail names, addresses or other profiles. Questions and answers are not written to
the log. The API key is stored encrypted and never shown again. Each profile can make 30 requests in 10 minutes.

Environment variables instead of the settings page (they lock the address and the key):

| Variable | |
|---|---|
| `DEPLEX_AI_CHAT_URL` | Server address, e.g. `http://ollama:11434` or `https://api.openai.com/v1`. |
| `DEPLEX_AI_CHAT_MODEL` | Model name, e.g. `llama3.1:8b`. |
| `DEPLEX_AI_CHAT_KEY` / `DEPLEX_AI_CHAT_KEY_FILE` | API key, or a file (Docker secret) holding it. |

A cloud service set with these still needs the administrator’s confirmation on the settings page.

## Coming next

Conversations about a film or series — while and after watching, also on a second screen — with the same on/off
choices and local memory of the conversation.
