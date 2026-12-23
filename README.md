# kite

**Your interests, fed.**<br />
kite keeps the things you follow, why each matters to you,
and brings you what's new for each one: papers, videos, Hacker News threads
and blog posts. One Rust binary and a SQLite file, on your own server.

Status: early. kite pulls each source on its own schedule, has an MCP
server, analyzes what it finds for each of your interests (through any
OpenAI-compatible API, by an agent you run over MCP, or both), and has a web
app for a computer and a phone.

## How it fits together

- **Two stages, each on its own schedule.** Fetching pulls each source when
  it's due, asks only for what changed, drops duplicates and obvious noise
  with plain rules, and stores new items as not analyzed. It never calls a
  model. Analysis then takes waiting items in batches and scores each one
  for the interests its source feeds.
- **An MCP server, always.** Agents read what kite found, analyze it, and
  add items of their own as a source.
- **Settings, not code.** Sources, schedules, analysis and limits are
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

On a computer it's a sidebar (Today, Saved, All, Ideas, Interests,
Sources, and Settings at the foot) beside the page. Today ranks what was
analyzed, with what's still waiting folded under it; All is everything
fetched, filtered by source, interest or analyzed; each source has its own
page with its schedule, the interests it feeds and what it found lately;
each interest's feed opens from Interests. On a phone it's a tab bar (Today,
More, Saved, Ideas), and it can be added to the Home Screen: it has a web
app manifest and icons, and runs full screen.
There is no offline mode; the feed needs the server.

Pages may load pictures from any https site (items' thumbnails live on
theirs) and nothing else from outside kite. No referrer is sent, so those
sites don't see what you read.

## Settings

Everything you tune is a setting in kite's database, listed at
`GET /api/settings` and changed with `PATCH /api/settings`
(`{"feed.today_hours": 48}`, several at once, all or nothing; `null`
puts one back). Tokens and API keys can be set but are never sent back.
The flags below only say how kite runs on the machine.

## Interests

You keep your interests in kite, on the Interests page, ranked in the
order you drag them into: a name, why it matters to you (needed; analysis
and ideas read it) and a switch. Items are analyzed, shown in Today and
turned into ideas only for the ones switched on.
`GET /api/interests` lists them first-ranked first, `POST /api/interests`
adds one at the bottom (`{"name", "why"}`), `PATCH /api/interests/{id}`
switches one (`{"on": false}`) or changes its name or why,
`PUT /api/interests/order` ranks them (`{"ids": [...]}`, every interest
once) and `DELETE` removes one (its items stay).

## Sources

A source is one place kite reads on a schedule. Each has its own interval
(a new one takes `sources.default_minutes`), and a failing one waits twice
as long after each failure, up to `sources.max_backoff_minutes`.
`GET /api/sources` lists them with how the last read went; `POST`,
`PATCH` and `DELETE` on `/api/sources` add, change and remove them, and
`POST /api/sources/{id}/run` reads one now. Feeds are asked only for what
changed since the last pull (ETag and Last-Modified), and Hacker News,
Hugging Face and Bluesky skip what kite already has.

Everything kite reads from another site (feeds, the readers' APIs,
shared pages) goes through one fetcher that reaches public addresses
only: it checks each address as written and as it resolves, connects to
the address it checked, and checks every redirect the same way, so a
link can't make kite reach this machine, your network or your tailnet.
`http.private_addresses` lets it in (for a feed on your own network),
`http.max_kb` caps how much it reads, and `http.max_redirects` how many
redirects it follows.

The fetcher can also run as a service of its own, `kite fetch --socket
PATH`, that kite reaches with `KITE_FETCHER=PATH`. It opens no database
and reads no settings (each request carries its limits), so it can run as
another user with no access to kite's data, and with private networks
walled off by the system as a second guard. [docs/setup.md](docs/setup.md)
sets it up with systemd.

Kinds of source:

| Kind | Config | What it reads |
| --- | --- | --- |
| `rss` | `url` | Any RSS or Atom feed: an arXiv listing (`https://rss.arxiv.org/rss/cs.LG`), a blog, a YouTube channel (`https://www.youtube.com/feeds/videos.xml?channel_id=...`), GitHub releases (`https://github.com/OWNER/REPO/releases.atom`). |
| `bluesky` | `follows` | Posts from each person, list or feed in `follows` (one per line: a handle like `@alice.bsky.social`, or a bsky.app address), through Bluesky's public API with no account: the newest `bluesky.posts_per_follow`, no replies, reposts only if `bluesky.reposts` is on, and only what's newer than the last pull. A post that links somewhere is stored as that link, with the post as its comments. |
| `hf_papers` | none | Hugging Face daily papers (`hf.papers_per_day` of them); a paper also on arXiv is stored once. |
| `hn_front` | none | The Hacker News front page (`hn.results_per_search` stories). |
| `hn_search` | `queries` | Hacker News stories from the last `hn.search_days` for each search in `queries` (one per line). |
| `agent` | none | Nothing: an agent you run adds its items with the MCP tool `add_items`. Its schedule is how often the agent should deliver, and kite marks the source late when it doesn't. |
| `shared` | none | Links you share: the Add link button, or `POST /api/shared` with `{url, title?, text?}` from a caller that can write. kite makes this one source itself the first time you share a link, and never pulls it. When the title or text is missing, kite reads the page for them (an X post's text comes from X's free oEmbed endpoint, `share.x_oembed_url`). Sharing doesn't save a link. To share from a phone or any page, see [docs/sharing.md](docs/sharing.md). |
| `youtube_search` | `queries` | YouTube videos from the last `youtube.search_days` for each search in `queries`, one call per search, never more than `youtube.daily_calls` a day (UTC). Needs `youtube.api_key`. |

What a source finds is stored once by its canonical address (tracking
parameters dropped, arXiv and Hugging Face papers by their arXiv id,
YouTube by video id) and filed under every interest the source feeds
(`"all_interests": true`, or the ones in `"interests"`) that's on; the
analysis then says how well it fits each. Noise rules are settings:
`noise.blocked_domains`, `noise.blocked_words` and `noise.hn_min_points`. Items you haven't saved are deleted
after `items.keep_days`.

## Analysis

Each item is analyzed once for every interest it's filed under: a score from
0 to 10, why, and a short summary. Two kinds of analyzer share the work, and
each takes a batch of waiting items that nobody else gets while it holds them
(`analysis.batch_size` items, held for `analysis.lease_minutes`):

- kite itself, through any OpenAI-compatible API, every
  `analysis.every_minutes`. Set `analysis.endpoint_url` (like
  `https://api.example.com/v1`), `analysis.model`, and `analysis.endpoint_key`
  if it needs one. `analysis.daily_items` caps how many items go to the model
  in a day. With no address set, kite leaves analysis to agents.
- an agent you schedule, like an hourly Claude run, over the MCP server.
  [docs/scheduled-run.md](docs/scheduled-run.md) has the prompt.

`GET /api/analysis` counts the items waiting, being analyzed and analyzed, and
shows how kite's own runs went; `POST /api/analysis/run` analyzes now, and
`POST /api/items/{id}/analyze-again` sends one item back to the queue.

Today ranks what was analyzed. Under it, folded away, are new items not
analyzed yet, with how many and why they wait: nothing analyzes, today's
`analysis.daily_items` is used up, or the next run takes them. With nothing
set up to analyze, that list opens and is the feed.

`ideas.by` says who makes the week's ideas: `agent` (the default, an agent
over MCP with `week_items` and `save_ideas`), `api` (kite, through the
analysis API) or `off`. With `api`, kite asks for up to
`ideas.per_interest` ideas per interest every `ideas.every_days`, and
`POST /api/ideas/run` does it now; `save_ideas` over MCP is refused unless
`ideas.by` is `agent`, so ideas are never made twice.

## App API

- `GET /api/feed?view=` with `today` (the default: the last `feed.today_hours`,
  scored at least `feed.min_score` under an interest that's on, best first,
  each score weighed by its interest's rank as `feed.rank_weight_percent`
  says, plus `waiting`: what's not analyzed yet), `interest&interest=ID`,
  `saved` or `all`. `all` takes `source=ID`, `interest=ID` and
  `analyzed=true|false`. Page back with `before=ID`.
- `GET /api/feed/counts`: unread per interest, saved, open ideas.
- `GET` or `PATCH /api/items/{id}` with `read`, `saved`, `hidden` or
  `feedback` (1, -1, 0).

## MCP

kite is an MCP server at `/mcp` (Streamable HTTP, stateless, POST only), so a
scheduled Claude run or any other agent can read what kite found, analyze it,
and add items of its own.
It sits behind the same login as the app; a read-only token can call only the
read tools. Everything the app can do also works over MCP: a test
(`src/mcp/coverage.rs`) fails when an API route has no tool.

| Tool | Does |
|---|---|
| `list_interests` | Active interests with why, how many items wait, and thumbs up/down titles; `all` adds the ones switched off |
| `add_interest`, `change_interest`, `rank_interests`, `remove_interest` | Interests as the Interests page manages them: add, switch on or off, rename, change why, rank, remove |
| `list_items` | Items newest first, by state (`unscored`: not analyzed yet; `unread`, `saved`, `hidden`, `all`), interest, kind or time |
| `get_item` | One item in full |
| `next_batch` | Takes a batch of items waiting for analysis, with their interests and your thumbs up/down; nobody else gets them until it's saved or runs out |
| `save_analysis` | Saves a batch's 0-10 scores, summaries and whys, all or none; records who analyzed |
| `list_sources` | Sources with their schedules, what they feed and how their last pull went, and the kinds kite reads |
| `add_source`, `change_source`, `remove_source`, `read_source` | Sources as the Sources page manages them: add, change, switch off, remove, read now |
| `add_items` | Adds items to a source of kind `agent`, filed under what that source feeds, up to 100 at a time |
| `mark_item` | Read, saved, hidden, thumbs up or down |
| `read_feed` | The feed as the app shows it: Today (with what still waits to be analyzed), an interest, saved, or all with filters |
| `feed_counts` | Unread per interest, saved, open ideas |
| `share_link` | Shares a link into the Shared source, as Add link does |
| `week_items` | An interest's best-scored items from the last `ideas.week_days` days |
| `save_ideas` | Saves ideas drawn from those items |
| `list_ideas` | Open or set-aside ideas |
| `dismiss_idea`, `restore_idea` | Sets an idea aside or brings it back |
| `run_ideas` | Makes ideas now through your API, when `ideas.by` is `api` |
| `analysis_status` | How many items wait, are held or are analyzed, and how analysis through your API stands |
| `analyze_again` | Puts an item back in the queue to be analyzed again |
| `run_analysis` | Analyzes waiting items now through your API |
| `list_settings` | Every setting with what it's for; keys show only whether they're set |
| `change_settings` | Changes settings, all or none; keys can be set but never read back |

Ideas also show at `GET /api/ideas`, and `POST /api/ideas/{id}/dismiss`
sets one aside. Ideas stay in kite.

## Login

kite has no login of its own and won't start without one in front of it.
A proxy such as Caddy with forward auth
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
| `KITE_FETCHER` | unset: kite fetches itself. A socket path: kite fetches through the fetch service listening there |

## Build and check

Both run in Docker, so the host needs only Docker.

```sh
scripts/check.sh   # web: svelte-check, tests, build; server: fmt, clippy, tests
deploy/build.sh    # a static x86_64 Linux binary at ./kite, web app inside
scripts/e2e.sh     # the whole app, end to end
```

`scripts/e2e.sh` builds kite, starts it behind Caddy with the Caddyfile
from `deploy/`, a stand-in login service and stand-ins for the sites kite
reads, and then uses kite the way you and a scheduled agent would: adding
interests and sources, pulling only what changed, analyzing over MCP and
through an API without doing an item twice, an agent adding items as a
source, and making ideas.

kite has no hosted CI: each pull request carries the output of
`scripts/check.sh`.

## Running it on a server

[docs/setup.md](docs/setup.md) goes from a fresh build to a working feed:
the systemd unit, Caddy with tessera (MCP included), your interests,
sources, analysis and Litestream backups. The files are in `deploy/`.

## Licence

[AGPL-3.0](LICENSE). Run, change and share kite freely. If you
run a changed version that other people use over a network, share your
changes with them.
