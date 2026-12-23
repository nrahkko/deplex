# AI assistant

Your own AI tool can help with Deplex: install it, add optional parts, find out what is wrong, tell what Deplex can do,
and write a bug report or an idea for the developers. Deplex does not include an AI for this and sends nothing to one: you
give the guide to the tool you already use.

| | You do | The assistant can |
|---|---|---|
| **1. Text** | attach one file to a conversation, with any model | ask, advise, and give commands that you run |
| **2. Agent** | import the skill into a tool that runs commands on the server | check, install, add parts and troubleshoot, after your yes |
| **3. Connected** | allow the read-only connection in Deplex | read the state of your server and suggest what to do |

## The guide

Every release has the same guide in three forms:

| File | For |
|---|---|
| [`deplex-assistant.md`](https://github.com/nrahkko/deplex/releases/latest/download/deplex-assistant.md) | Any model, also a small local one: about 8,000 tokens |
| [`deplex-assistant-full.md`](https://github.com/nrahkko/deplex/releases/latest/download/deplex-assistant-full.md) | Large models: the guide and the whole documentation, about 45,000 tokens |
| [`deplex-assistant.zip`](https://github.com/nrahkko/deplex/releases/latest/download/deplex-assistant.zip) | A skill: a folder with `SKILL.md`, references, a troubleshooting script and texts for your own project |

The skill follows the open [Agent Skills](https://agentskills.io) format, which many AI tools read. Unpack the folder
`deplex-assistant` where your tool keeps its skills (Claude Code: `~/.claude/skills/`), or import it in the tool's
settings (Open WebUI: *Workspace → Skills*). In a tool without skills, attach `deplex-assistant.md`, or add it to a
project's knowledge.

Then ask, for example:

- *Help me install Deplex on this computer. My films are in /srv/media.*
- *Add my NVIDIA card to Deplex.*
- *This film stutters. Why?*
- *What can Deplex do that I am not using yet?*
- *Make a project for looking after my Deplex.*

**The assistant's rules:** it shows every change and waits for your yes, never asks for passwords or keys, never opens
Deplex's port to the internet and never touches your media. AI can still be wrong, so read a command before you accept
it. Do not paste passwords, the setup token or `.env` into a conversation.

## Checking and troubleshooting scripts

Both work without any AI, and neither changes anything:

```sh
sh install.sh --check --media /srv/media     # is this computer ready for Deplex? (Windows: install.ps1 -Check)
sh deplex-doctor.sh                          # a report of an installed Deplex (Windows: deplex-doctor.ps1)
```

The [doctor script](https://github.com/nrahkko/deplex/releases/latest/download/deplex-doctor.sh) is in the skill and in
every release. It hides secrets, names, addresses and media paths, and leaves out Jellyfin's log. Read the report before you
share it.

## Connecting to your server (MCP)

An AI tool that speaks [MCP](https://modelcontextprotocol.io) can read the state of a running Deplex. The connection is
**off by default** and **read-only**.

1. **Administration → Server settings → AI assistant** (the owner's main profile): *Allow the connection*.
2. Create a token for each tool. It is shown once, works only for this connection, and expires (90 days by default).
3. In the AI tool, add an MCP server of the type *Streamable HTTP*: the address `http://<your server>:8080/mcp` (or your
   https address with `/mcp`), and the token as a bearer token.

| Tool | |
|---|---|
| Claude Code | `claude mcp add --transport http deplex http://192.168.1.10:8080/mcp --header "Authorization: Bearer dplx_…"` |
| Open WebUI | the *+* in its admin settings for integrations, type *MCP (Streamable HTTP)*, authentication *Bearer* |

| Reads | |
|---|---|
| `get_status` | version, access level, engine, library types and counts, optional parts |
| `get_tasks` | scheduled tasks and failures |
| `get_playback` | how running streams play and why, never who or what |
| `get_log` | Deplex's own warnings and errors, with names, addresses and paths hidden |
| `check_update` | the newest release and its warnings (asks github.com) |
| `search_docs` | the documentation of your version |
| `draft_issue` | a filled-in GitHub form for you to check and send; it sends nothing |

- **Never:** accounts, profiles, watching history, names of titles or libraries, settings, keys or passwords. The token does
  not open any other part of Deplex.
- **Only from home:** requests must come from a private address or `DEPLEX_HOME_NETWORKS`. An AI service that runs in the
  cloud cannot reach a Deplex at home; use the doctor script's report with it.
- **Cloud models:** if your tool uses one, what it reads here goes to that service.
- **Limits:** 60 calls a minute and ten tokens. Each call leaves a line in the log.
- **Off again:** turning the connection off removes every token at once, and `/mcp` answers *404*.

## Bug reports and ideas

The assistant looks for the same report, writes yours without private details and shows it to you. After your yes it
sends it if your AI tool is connected to your own GitHub account; otherwise you get a link to a filled-in form and press
*Submit*. Either way it goes out in your name, with a line that tells it was written with an AI assistant. Security
problems go privately through [SECURITY.md](../SECURITY.md).
