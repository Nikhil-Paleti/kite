# kite

**Your interests, fed.**<br />
kite reads your [slate](https://github.com/Nikhil-Paleti/slate) Interests
and brings you what's new for each one: papers, videos, Hacker News threads
and blog posts. One Rust binary and a SQLite file, on your own server.

Status: early. This is the server's skeleton: login, database and build.
The plan is in five milestones: fetching sources, an MCP server, scoring
that you choose (off, a scheduled agent run over MCP, or any
OpenAI-compatible API), and a web app.

## How it fits together

- **Fetching needs no model.** kite pulls its sources on a timer, drops
  duplicates and obvious noise with plain rules, and stores the items.
- **An MCP server, always.** Agents read new items and write scores and
  summaries back.
- **Settings, not code.** Sources, intervals, scoring and limits are
  settings kept in kite's database. No provider or model is built in.

## Try it locally

You need Rust 1.85 or newer.

```sh
cargo run -- --dev me
curl http://127.0.0.1:7879/api/me
```

`--dev` skips login, and only debug builds have it.

## Settings

Everything you tune is a setting in kite's database, listed at
`GET /api/settings` and changed with `PATCH /api/settings`
(`{"slate.sync_minutes": 30}`, several at once, all or nothing; `null`
puts one back). Tokens and API keys can be set but are never sent back.
The flags below only say how kite runs on the machine.

## Reading slate

Set `slate.url` to your slate's address and `slate.token` to a read-only
agent token for it (made on tessera's admin site). kite reads
`/api/interests` every `slate.sync_minutes` and keeps a copy:
`GET /api/interests` shows it and how the last sync went, and
`POST /api/interests/sync` syncs now. kite never changes your interests.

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
  `research` (arXiv and Hugging Face papers), `youtube`, `saved` or `all`.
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
| `list_ideas` | Open, sent or set-aside ideas |
| `send_idea` | Sends an idea to slate as a task (needs `slate.write_token`) |

Ideas also show at `GET /api/ideas`, and `POST /api/ideas/{id}/send` or
`/dismiss` acts on one. A sent idea lands in `slate.ideas_space`, or the
interest's first space when that's empty.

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
scripts/check.sh   # cargo fmt --check, clippy with warnings as errors, tests
deploy/build.sh    # a static x86_64 Linux binary at ./kite
```

kite has no hosted CI: each pull request carries the output of
`scripts/check.sh`.

## Licence

[AGPL-3.0](LICENSE), like slate. Run, change and share kite freely. If you
run a changed version that other people use over a network, share your
changes with them.
