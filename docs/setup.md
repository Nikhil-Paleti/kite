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

Then add its fetch service, below, before you start it:

```sh
sudo systemctl enable --now kite
curl -s http://127.0.0.1:8002/healthz   # ok
```

### The fetch service

Everything kite reads from other sites (feeds, the readers' APIs, shared
pages) goes through its fetch service, `kite fetch`, from the same
binary. `deploy/kite-fetch.service` runs it as its own `kite-fetch` user,
with no access to kite's database, keys or `/etc/kite`, and has systemd
drop its connections to this machine, link-local addresses, private
networks and the shared range tailnets use (100.64.0.0/10), IPv4 and
IPv6. kite checks every address and redirect itself as well; the unit
is the second wall, and it holds even with `http.private_addresses` on.

From the `deploy/` folder, once:

```sh
sudo useradd --system --no-create-home --shell /usr/sbin/nologin kite-fetch
sudo install -m 644 kite-fetch.service /etc/systemd/system/kite-fetch.service
sudo install -d /etc/systemd/system/kite.service.d
sudo install -m 644 kite.service.d/fetch.conf /etc/systemd/system/kite.service.d/fetch.conf
sudo systemctl daemon-reload
```

`fetch.conf` is a drop-in for `kite.service`, so your own drop-ins
(`KITE_OWNER`) stay as they are. It makes kite start the fetch service,
join its group to reach its socket (`/run/kite-fetch/fetch.sock`, mode
660) and fetch only through it. The fetch service stops and starts with
kite, so installing a new kite binary, by hand or with otto, restarts both
on the new binary. On a server kite already runs on, install a kite with
`kite fetch` in it first, then run the lines above and
`sudo systemctl restart kite`. To check it:

```sh
systemctl is-active kite-fetch                              # active
sudo journalctl -u kite | grep "fetch service"              # fetching through kite's fetch service
```

With localhost walled off, the fetch service can't use systemd-resolved's
stub at 127.0.0.53, so it asks the DNS servers systemd-resolved itself
uses (`/run/systemd/resolve/resolv.conf`). If one of those is on a private
address, or you want kite to read a feed on your own network, allow just
that address with `sudo systemctl edit kite-fetch`:

```ini
[Service]
IPAddressAllow=192.168.1.20
```

`scripts/unit-check.sh ./kite` runs these units on a real systemd in
Docker and checks that the wall holds.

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

## 4. Add your interests

Open **Interests** in the sidebar and press **Add interest** for each
thing you follow, with why it matters to you: analysis and ideas read it.
Drag them into order; the top one counts most in Today. Switch one off and
its items aren't analyzed, it leaves Today, and no ideas are made for it.

## 5. Add sources

Open **Sources** in the sidebar and press **Add source**. kite reads any
RSS or Atom feed (an arXiv listing like `https://rss.arxiv.org/rss/cs.LG`,
a blog, a YouTube channel), the Hacker News front page or a Hacker News
search for what you type in, Hugging Face daily papers, the people, lists and feeds you follow on
Bluesky, or a YouTube search
for what you type in (needs `youtube.api_key`, under **Settings**,
**Readers**). A source of kind agent is one an agent fills over MCP. Each
source feeds the interests you pick (all of them at first) and is pulled on
its own schedule, in minutes, hours or days. The Sources page shows how each
last went and when the next pull is; a source's name opens its own page,
where you change it, pull it now and see what it found lately.

To add a single link, press **Add link**: it goes into a source called
Shared. To share links from your phone or any page, see
[sharing.md](sharing.md).

## 6. Choose who analyzes

Analysis scores each new item 0 to 10 for the interests it's filed under,
with a summary and a reason. Either or both can do it; they share the work a
batch at a time, so no item is done twice:

- kite itself, through any OpenAI-compatible API. Set
  `analysis.endpoint_url`, `analysis.endpoint_key` and `analysis.model` to
  whichever provider and model you like; how often it runs and how much it
  spends a day are settings too.
- an agent you schedule over MCP. Connect it to
  `https://kite.example.com/mcp` with a read-write token and use the prompt
  in [scheduled-run.md](scheduled-run.md), hourly.

Until something analyzes, Today shows new items newest first. Settings,
Analysis shows what's waiting and how the last run went.

Ideas come once a week. **Settings**, **Ideas**, **Who makes ideas** picks an
agent over MCP (the default; the same prompt covers it), kite through the
API above, or nobody.

## 7. Back up

`deploy/litestream.yml`, `litestream.service` and `litestream.env.example`
stream the database to an S3-compatible bucket. Follow their comments. The
items can be fetched again; the backup keeps your settings, sources,
interests, marks and ideas.

To restore on a new server, stop kite and run
`litestream restore -config /etc/kite/litestream.yml /var/lib/kite/kite.db`
as the kite user before starting it.

## Updating

Build a new binary, then:

```sh
sudo install -m 755 kite /usr/local/bin/kite && sudo systemctl restart kite
```

Restarting kite restarts its fetch service too.
