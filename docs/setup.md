# Setting up kite

Everything you need to run kite on a server, from nothing to a feed. The
[README](../README.md) has the short version. [`deploy/`](../deploy) has
the files this uses: a systemd unit, a Caddyfile and Litestream backups,
with tessera as the example login service.

## 1. Build

```sh
deploy/build.sh   # a static x86_64 Linux binary at ./kite, in Docker
```

The web app is built into the binary, so the server needs nothing else.
Migrations run on start.

## 2. Install and start

Copy `kite` and `deploy/kite.service` to the server and follow the
comments at the top of `kite.service`: install the binary, add a `kite`
user, make the proxy secret in `/etc/kite/proxy-secret`, and name yourself
in a drop-in (`KITE_OWNER`, exactly as your login service names you).

```sh
sudo systemctl enable --now kite
curl -s http://127.0.0.1:8002/healthz   # ok
```

## 3. Put it behind your login

kite has no login of its own and refuses every request that doesn't carry
the proxy secret. With tessera:

- Add the `kite.example.com` block from `deploy/Caddyfile` to Caddy, with
  your own host name, and put `KITE_PROXY_SECRET=<the same secret>` in
  Caddy's root-only env file.
- Add `https://kite.example.com` to `TESSERA_MCP_RESOURCES`, so MCP
  clients can sign in to kite's `/mcp` with OAuth.
- Reload Caddy and tessera, then open the site: tessera signs you in and
  kite's feed opens, empty.

Any other proxy works if it drops the client's own identity headers, sets
the user header (`KITE_USER_HEADER`) and sends the secret in
`X-Kite-Proxy-Secret`. For agents it also names the token
(`KITE_AGENT_HEADER`) and its scope, `read` or `read-write`
(`KITE_SCOPE_HEADER`).

## 4. Connect slate

In your login service make one agent token for slate. kite only reads
your Interests, so read-only is enough; a read-write token works too. Then
in kite's Settings:

- `slate.url`: your slate's address.
- `slate.token`: the token.

Press the pencil beside **Interests** in the sidebar, then **Sync from slate**. Your Interests
show as blocks; press one to switch it off, and add any kite-only
interests there too. The sidebar lists the ones switched on.

## 5. Add sources and watch terms

In **Settings**, each kind of source has its own page (Hacker News,
arXiv, Hugging Face, Blogs and feeds, YouTube) with its settings and an
**Add source** button. kite reads any RSS or Atom feed (an arXiv listing
like `https://rss.arxiv.org/rss/cs.LG`, a blog, a YouTube channel), the
Hacker News front page or a Hacker News search for your watch terms,
Hugging Face daily papers, or a YouTube search for your watch terms
(needs `youtube.api_key`). The sidebar has a feed for each kind.
Each source is for every interest or one, and reads on its own interval.

On an interest's feed, **Watch terms** sets the words kite searches for
and looks for in new items, like `speculative decoding`.

## 6. Choose how items are scored

`scoring.mode` in Settings:

- `mcp` (the default): a scheduled agent scores items over MCP. Connect it
  to `https://kite.example.com/mcp` with a read-write token and use the
  prompt in [scheduled-run.md](scheduled-run.md), hourly.
- `endpoint`: kite scores items itself through any OpenAI-compatible API.
  Set `scoring.endpoint_url`, `scoring.endpoint_key` and `scoring.model`
  to whichever provider and model you like; spend limits are settings too.
- `off`: items show unscored, newest first.

The Settings page shows how scoring last went and what's waiting.

## 7. Back up

`deploy/litestream.yml`, `litestream.service` and `litestream.env.example`
stream the database to an S3-compatible bucket. Follow their comments. The
items can be fetched again; the backup keeps your settings, sources,
watch terms, marks and ideas.

To restore on a new server, stop kite and run
`litestream restore -config /etc/kite/litestream.yml /var/lib/kite/kite.db`
as the kite user before starting it.

## Updating

Build a new binary, then:

```sh
sudo install -m 755 kite /usr/local/bin/kite && sudo systemctl restart kite
```
