# kite

**Your interests, fed.**<br />
kite reads your [slate](https://github.com/Nikhil-Paleti/slate) Interests
and brings you what's new for each one: papers, videos, Hacker News threads
and blog posts. One Rust binary and a SQLite file, on your own server.

Status: early. kite fetches its sources, has an MCP server, scores items
the way you choose (off, a scheduled agent run over MCP, or any
OpenAI-compatible API), and has a web app for a computer and a phone.

## How it fits together

- **Fetching needs no model.** kite pulls its sources on a timer, drops
  duplicates and obvious noise with plain rules, and stores the items.
- **An MCP server, always.** Agents read new items and write scores and
  summaries back.
- **Settings, not code.** Sources, intervals, scoring and limits are
  settings kept in kite's database. No provider or model is built in.

## Try it locally

You need Rust 1.85 or newer, and Node 22 or newer for the web app.

```sh
(cd web && npm ci && npm run build)
cargo run -- --dev me
```

Then open http://127.0.0.1:7879. `--dev` skips login, and only debug
builds have it. To work on the web app, run `npm run dev` in `web/` as
well and open the address it prints; it passes `/api` on to kite.

## Web app

`web/` is a Svelte app on [mica](https://github.com/Nikhil-Paleti/mica),
the UI kit my apps share. `npm run build` writes `web/dist`, which is
embedded in the binary when it's built, so kite is still one file. A
binary built without it answers every page with a 503 saying so.

On a computer it's a sidebar of places (Today, Saved, each interest, each
source) beside the feed. On a phone it's a tab bar, and it can be added to
the Home Screen: it has a web app manifest and icons, and runs full screen.
There is no offline mode; the feed needs the server.

Pages may load pictures from any https site (items' thumbnails live on
theirs) and nothing else from outside kite. No referrer is sent, so those
sites don't see what you read.

## Settings

Everything you tune is a setting in kite's database, listed at
`GET /api/settings` and changed with `PATCH /api/settings`
(`{"slate.sync_minutes": 30}`, several at once, all or nothing; `null`
puts one back). Tokens and API keys can be set but are never sent back.
The flags below only say how kite runs on the machine.

## Reading slate

Set `slate.url` to your slate's address and `slate.token` to an agent
token for it (read-only is enough) (made on tessera's admin site). kite reads
`/api/interests` every `slate.sync_minutes` and keeps a copy:
`GET /api/interests` shows it and how the last sync went, and
`POST /api/interests/sync` syncs now. kite never changes your interests.

Each interest has a switch, kept in kite: kite fetches, scores and makes
ideas only for the ones switched on. A slate interest starts on when it's
active there, and a sync never changes the switch. You can also add
interests in kite alone, on the Interests page; slate never sees them.
`POST /api/interests` adds one, `PATCH /api/interests/{id}` switches one
(`{"on": false}`) or renames one added in kite, and `DELETE` removes one
added in kite.

Each interest can have watch terms, the words kite looks for in new items
(like `tokio` or `speculative decoding`). They live in kite, not slate:
`PUT /api/interests/{id}/watch-terms` with `{"terms": [...]}` replaces an
interest's list, and `GET /api/interests` shows them.

## Sources

A source is one place kite reads on a schedule. Each has its own interval
(a new one takes `sources.default_minutes`), and a failing one waits twice
as long after each failure, up to `sources.max_backoff_minutes`.
`GET /api/sources` lists them with how the last read went; `POST`,
`PATCH` and `DELETE` on `/api/sources` add, change and remove them, and
`POST /api/sources/{id}/run` reads one now.

Kinds of source:

| Kind | Config | What it reads |
| --- | --- | --- |
| `rss` | `url` | Any RSS or Atom feed: an arXiv listing (`https://rss.arxiv.org/rss/cs.LG`), a blog, a YouTube channel (`https://www.youtube.com/feeds/videos.xml?channel_id=...`), GitHub releases (`https://github.com/OWNER/REPO/releases.atom`). |
| `hf_papers` | none | Hugging Face daily papers (`hf.papers_per_day` of them); a paper also on arXiv is stored once. |
| `hn_front` | none | The Hacker News front page (`hn.results_per_search` stories). |
| `hn_search` | none | Hacker News stories from the last `hn.search_days` that mention each active interest's watch terms; tied to an interest, only that one's. |
| `youtube_search` | none | YouTube videos from the last `youtube.search_days` for each watch term, one search per term, never more than `youtube.daily_calls` a day (UTC). Needs `youtube.api_key`. |

What a source finds is stored once by its canonical address (tracking
parameters dropped, arXiv and Hugging Face papers by their arXiv id,
YouTube by video id) and filed under every active interest whose watch
terms it mentions, or under the source's own interest. Noise rules are
settings: `noise.blocked_domains`, `noise.blocked_words` and
`noise.hn_min_points`. A source with `"only_matching": true` in its config
keeps only items that fit an interest. Items you haven't saved are deleted
after `items.keep_days`.

## Scoring

`scoring.mode` says who scores and summarizes items:

- `mcp` (the default): an agent you schedule, like an hourly Claude run, reads
  `list_items` and writes `score_items` over the MCP server, and makes the
  week's ideas. [docs/scheduled-run.md](docs/scheduled-run.md) has the prompt.
- `endpoint`: kite asks a model itself, at any OpenAI-compatible API. Set
  `scoring.endpoint_url` (like `https://api.example.com/v1`), `scoring.model`,
  and `scoring.endpoint_key` if it needs one. `scoring.daily_items` caps how
  many items go to the model in a day.
- `off`: items stay unscored.

`GET /api/scoring` shows the mode, how many items wait, today's count and how
the last run went; `POST /api/scoring/run` scores now. In endpoint mode kite
also asks for up to `ideas.per_interest` ideas per interest every
`ideas.every_days`; `POST /api/ideas/run` does it now.

## App API

- `GET /api/feed?view=` with `today` (the default: the last `feed.today_hours`,
  scored at least `feed.min_score`, best first), `interest&interest=ID`, `hn`,
  `arxiv` (arXiv feeds), `hf` (Hugging Face papers), `blogs` (other feeds),
  `youtube`, `saved` or `all`. `research` (every arXiv paper) still works.
  Page back with `before=ID`.
- `GET /api/feed/counts`: unread per interest, saved, open ideas.
- `GET` or `PATCH /api/items/{id}` with `read`, `saved`, `hidden` or
  `feedback` (1, -1, 0).

## MCP

kite is an MCP server at `/mcp` (Streamable HTTP, stateless, POST only), so a
scheduled Claude run or any other agent can read what kite found and score it.
It sits behind the same login as the app; a read-only token can call only the
read tools.

| Tool | Does |
|---|---|
| `list_interests` | Active interests with why, notes, watch terms, how many items wait, and thumbs up/down titles |
| `list_items` | Items newest first, by state (`unscored`, `unread`, `saved`, `hidden`, `all`), interest, kind or time |
| `get_item` | One item in full |
| `score_items` | Saves 0-10 scores with a summary and why, per item and interest, up to 100 at a time; records who scored |
| `mark_item` | Read, saved, hidden, thumbs up or down |
| `week_items` | An interest's best-scored items from the last `ideas.week_days` days |
| `save_ideas` | Saves ideas drawn from those items |
| `list_ideas` | Open or set-aside ideas |

Ideas also show at `GET /api/ideas`, and `POST /api/ideas/{id}/dismiss`
sets one aside. Ideas stay in kite: kite only reads slate.

## Login

kite has no login of its own and won't start without one in front of it,
the same way slate works. A proxy such as Caddy with forward auth
([tessera](https://github.com/Nikhil-Paleti/tessera), Authelia and the like)
signs you in and passes on who you are:

| Setting | Default |
| --- | --- |
| `KITE_ADDR` | `127.0.0.1:7879` (loopback only) |
| `KITE_DB` | `kite.db` |
| `KITE_PROXY_SECRET_FILE` | required: the secret the proxy sends in `X-Kite-Proxy-Secret` (`openssl rand -hex 32`, `chmod 600`) |
| `KITE_OWNER` | required: the one user kite serves, as the proxy names them |
| `KITE_USER_HEADER` | `Remote-User` (`X-Tessera-User` behind tessera) |
| `KITE_AGENT_HEADER` | unset: the header naming an agent's token (`X-Tessera-Token`) |
| `KITE_SCOPE_HEADER` | unset: `read` or `read-write` (`X-Tessera-Scope`) |

## Build and check

Both run in Docker, so the host needs only Docker.

```sh
scripts/check.sh   # web: svelte-check, tests, build; server: fmt, clippy, tests
deploy/build.sh    # a static x86_64 Linux binary at ./kite, web app inside
SLATE_DIR=../slate scripts/e2e.sh   # the whole app, end to end
```

`scripts/e2e.sh` builds kite and slate, starts them behind Caddy with the
Caddyfiles from `deploy/`, a stand-in login service and stand-ins for the
sites kite reads, and then uses kite the way you and a scheduled agent
would: syncing interests from slate, reading sources, scoring over MCP and
through an API, and sending an idea to slate.

kite has no hosted CI: each pull request carries the output of
`scripts/check.sh`.

## Running it on a server

[docs/setup.md](docs/setup.md) goes from a fresh build to a working feed:
the systemd unit, Caddy with tessera (MCP included), connecting slate,
sources, scoring and Litestream backups. The files are in `deploy/`.

## Licence

[AGPL-3.0](LICENSE), like slate. Run, change and share kite freely. If you
run a changed version that other people use over a network, share your
changes with them.
