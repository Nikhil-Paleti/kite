"""Stand-ins for the outside world in kite's end-to-end run (scripts/e2e.sh).

Port 7000: a login service shaped like tessera's forward auth.
Port 9000: an RSS feed, Hacker News search, Hugging Face papers, YouTube
search, Bluesky's public API, and an OpenAI-compatible chat endpoint.
"""
import json, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse, parse_qs

OWNER = "me"
TOKENS = {  # bearer token -> (agent name, scope)
    "tok-kite-read": ("kite", "read"),
    "tok-agent": ("scheduled-run", "read-write"),
}
LOG = []

class Base(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass
    def send(self, code, body=b"", ctype="application/json", headers=()):
        if isinstance(body, (dict, list)):
            body = json.dumps(body).encode()
        elif isinstance(body, str):
            body = body.encode()
        self.send_response(code)
        self.send_header("content-type", ctype)
        self.send_header("content-length", str(len(body)))
        for k, v in headers:
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body)

class Login(Base):
    def do_GET(self):
        path = urlparse(self.path).path
        auth = self.headers.get("authorization", "")
        bearer = auth[7:] if auth.lower().startswith("bearer ") else None
        if bearer in TOKENS:
            name, scope = TOKENS[bearer]
            return self.send(200, b"", headers=[("X-Tessera-User", OWNER), ("X-Tessera-Via", "token"),
                                                ("X-Tessera-Token", name), ("X-Tessera-Scope", scope)])
        if path == "/verify" and "tessera_session=good" in self.headers.get("cookie", ""):
            return self.send(200, b"", headers=[("X-Tessera-User", OWNER), ("X-Tessera-Via", "session"),
                                                ("X-Tessera-Token", "-"), ("X-Tessera-Scope", "read-write")])
        if path.startswith("/.well-known/oauth-protected-resource"):
            return self.send(200, {"resource": "kite", "authorization_servers": ["http://login.test"]})
        self.send(401, {"error": "sign in"})

NOW = int(time.time())

def rss():
    items = "".join(
        f"<item><title>{t}</title><link>https://blog.example/{i}</link>"
        f"<description>{d}</description><pubDate>{time.strftime('%a, %d %b %Y %H:%M:%S GMT', time.gmtime(NOW - i * 3600))}</pubDate></item>"
        for i, (t, d) in enumerate([
            ("Speculative decoding, explained", "How draft models make LLMs faster."),
            ("Async Rust in 2026", "tokio and axum, a year on."),
            ("A gardening diary", "Tomatoes, again."),
        ], 1))
    return f'<?xml version="1.0"?><rss version="2.0"><channel><title>Example blog</title>{items}</channel></rss>'

class World(Base):
    def do_GET(self):
        u = urlparse(self.path)
        q = {k: v[0] for k, v in parse_qs(u.query).items()}
        LOG.append(u.path)
        if u.path == "/feed.xml":
            return self.send(200, rss(), "application/rss+xml")
        if u.path == "/hn/api/v1/search":
            if q.get("tags") == "front_page":
                hits = [
                    {"objectID": "9001", "title": "Show HN: kite-like feed readers compared", "url": "https://hn.example/feeds",
                     "author": "pg", "points": 320, "created_at_i": NOW - 7200},
                    {"objectID": "9002", "title": "Ask HN: Rust or Go for a small service?", "url": None,
                     "story_text": "<p>Asking &amp; wondering</p>", "points": 90, "created_at_i": NOW - 3600},
                ]
            else:
                term = q.get("query", "")
                hits = [{"objectID": f"s-{term}", "title": f"New results on {term}", "url": f"https://news.example/{term.replace(' ', '-')}",
                         "points": 55, "created_at_i": NOW - 1800}]
            return self.send(200, {"hits": hits})
        if u.path == "/hf/api/daily_papers":
            return self.send(200, [
                {"paper": {"id": "2612.01234", "title": "Faster speculative decoding with tiny drafts",
                           "summary": "A small draft model doubles throughput.", "authors": [{"name": "A. Author"}],
                           "publishedAt": "2026-12-16T00:00:00.000Z", "upvotes": 40}},
            ])
        if u.path == "/yt/youtube/v3/search":
            if q.get("key") != "yt-key":
                return self.send(403, {"error": "bad key"})
            term = q.get("q", "")
            return self.send(200, {"items": [
                {"id": {"videoId": f"v{abs(hash(term)) % 10**8}"},
                 "snippet": {"title": f"Talk: {term} in practice", "description": "A conference talk.",
                             "channelTitle": "Conf", "publishedAt": "2026-12-15T00:00:00Z",
                             "thumbnails": {"medium": {"url": "https://i.ytimg.com/vi/x/mqdefault.jpg"}}}}]})
        if u.path == "/bsky/xrpc/app.bsky.feed.getAuthorFeed":
            who = q.get("actor", "")
            iso = lambda t: time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(t))
            return self.send(200, {"feed": [
                {"post": {"uri": f"at://did:plc:{who}/app.bsky.feed.post/b1", "author": {"handle": who, "displayName": "Alice"},
                          "record": {"text": "Notes on tokio's new scheduler\nThread below.", "createdAt": iso(NOW - 600)}}},
                {"post": {"uri": f"at://did:plc:{who}/app.bsky.feed.post/b2", "author": {"handle": who},
                          "record": {"text": "Good read", "createdAt": iso(NOW - 1200)},
                          "embed": {"$type": "app.bsky.embed.external#view", "external": {
                              "uri": "https://blog.example/1", "title": "Speculative decoding, explained",
                              "description": "How draft models make LLMs faster."}}}},
                {"post": {"uri": f"at://did:plc:{who}/app.bsky.feed.post/b3", "author": {"handle": who},
                          "record": {"text": "a reply", "createdAt": iso(NOW - 60), "reply": {"root": {}, "parent": {}}}}},
            ]})
        if u.path.startswith("/pages/"):
            name = u.path.rsplit("/", 1)[-1]
            return self.send(200, f"""<html><head><title>{name.title()} notes</title>
                <meta name="description" content="What we learned about {name}."></head>
                <body><nav><p>Home</p></nav><article><p>Fused {name} run <a href="/x">twice</a> as fast.</p></article></body></html>""",
                             "text/html; charset=utf-8")
        if u.path == "/oembed":
            if q.get("url") != "https://x.com/tri_dao/status/1234":
                return self.send(404, {"error": "no such post"})
            return self.send(200, {"author_name": "Tri Dao", "url": q["url"],
                                   "html": '<blockquote class="twitter-tweet"><p lang="en" dir="ltr">FlashAttention 4 is out<br><br>'
                                           'It&#39;s fast</p>&mdash; Tri Dao (@tri_dao)</blockquote>'})
        if u.path == "/log":
            return self.send(200, LOG)
        self.send(404, {"error": "no such stub"})

    def do_POST(self):
        u = urlparse(self.path)
        LOG.append("POST " + u.path)
        body = json.loads(self.rfile.read(int(self.headers.get("content-length", 0))) or b"{}")
        if u.path != "/llm/v1/chat/completions":
            return self.send(404, {"error": "no such stub"})
        if self.headers.get("authorization") != "Bearer llm-key":
            return self.send(401, {"error": "bad key"})
        user = json.loads(body["messages"][-1]["content"])
        if "items" in user:
            # A stand-in model: it knows what a few interests are about.
            knows = {"rust": ["rust", "tokio", "axum"],
                     "machine learning": ["machine learning", "speculative decoding", "inference"]}
            names = {n["id"]: n["name"] for n in user["interests"]}
            analyses = []
            for it in user["items"]:
                title = (it.get("title") or "").lower()
                for nid in it["interests"]:
                    name = names[nid].lower()
                    hit = any(w in title for w in knows.get(name, [name]))
                    analyses.append({"item": it["id"], "interest": nid, "score": 8 if hit else 2,
                                     "summary": f"About {it.get('title')}.",
                                     "why": f"About {names[nid]}." if hit else "Off topic."})
            answer = {"analyses": analyses}
        else:
            week = user.get("week") or []
            answer = {"ideas": [{"title": f"Try what's new in {user['interest']['name']}",
                                 "body": "Read the top item and write a short note.",
                                 "items": [w["id"] for w in week[:2]]}] if week else []}
        self.send(200, {"choices": [{"message": {"role": "assistant", "content": "```json\n" + json.dumps(answer) + "\n```"}}]})

for port, h in ((7000, Login), (9000, World)):
    threading.Thread(target=ThreadingHTTPServer(("0.0.0.0", port), h).serve_forever, daemon=True).start()
print("stubs up", flush=True)
threading.Event().wait()
