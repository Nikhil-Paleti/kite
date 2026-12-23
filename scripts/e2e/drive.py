"""Drives kite end to end through Caddy and the stand-in login, as its owner
and as a scheduled agent would. Prints one line per check; exits 1 on the
first failure."""
import json, sys, urllib.request, urllib.error

KITE = "http://kite.localhost"
ME = {"cookie": "tessera_session=good"}
passed = 0

def call(method, url, body=None, headers=None):
    h = {"content-type": "application/json", **(headers or {})}
    if method != "GET" and "cookie" in h:
        h["origin"] = url.split("/api")[0].split("/mcp")[0]
    req = urllib.request.Request(url, method=method, headers=h,
                                 data=None if body is None else json.dumps(body).encode())
    try:
        with urllib.request.urlopen(req, timeout=30) as r:
            raw = r.read()
            return r.status, (json.loads(raw) if raw and r.headers.get_content_type() == "application/json" else raw)
    except urllib.error.HTTPError as e:
        raw = e.read()
        try:
            return e.code, json.loads(raw)
        except Exception:
            return e.code, raw

def check(what, ok, detail=""):
    global passed
    print(("ok   " if ok else "FAIL ") + what + (f": {detail}" if detail and not ok else ""), flush=True)
    if not ok:
        sys.exit(1)
    passed += 1

def mcp(token, name, args):
    s, b = call("POST", f"{KITE}/mcp", {"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                                        "params": {"name": name, "arguments": args}},
                {"authorization": f"Bearer {token}", "accept": "application/json, text/event-stream"})
    assert s == 200, (s, b)
    r = b["result"]
    text = r["content"][0]["text"]
    try:
        text = json.loads(text)
    except Exception:
        pass
    return r.get("isError", False), text

# The way in.
s, _ = call("GET", f"{KITE}/")
check("signed out, the login service turns you away", s == 401, s)
s, _ = call("GET", "http://127.0.0.1:8002/api/feed", headers={"x-tessera-user": "me"})
check("kite's port refuses a request without the proxy secret", s == 401, s)
s, b = call("GET", f"{KITE}/", headers=ME)
check("signed in, the web app loads", s == 200 and b"<script" in b, s)
s, b = call("GET", f"{KITE}/manifest.webmanifest")
check("the manifest is open for the Home Screen", s == 200, s)
share_target = json.loads(b).get("share_target", {}) if isinstance(b, bytes) else b.get("share_target", {})
check("the manifest puts kite in a phone's share sheet", share_target.get("action") == "/share"
      and share_target.get("params") == {"title": "title", "text": "text", "url": "url"}, share_target)
s, b = call("GET", f"{KITE}/share?url=https%3A%2F%2Fa.example%2Fp&title=A", headers=ME)
check("a shared link opens the app", s == 200 and b"<script" in b, s)
s, b = call("GET", f"{KITE}/api/me", headers=ME)
check("kite knows who's signed in", s == 200 and b["user"] == "me" and b["via"] == "session", b)

# kite's settings, as on the Settings page.
W = "http://127.0.0.1:9000"
s, b = call("PATCH", f"{KITE}/api/settings", {
    "hn.api_url": f"{W}/hn/api/v1", "hf.api_url": f"{W}/hf/api",
    "youtube.api_url": f"{W}/yt/youtube/v3", "youtube.api_key": "yt-key", "bluesky.api_url": f"{W}/bsky"}, ME)
check("settings saved in one go", s == 200, b)
check("secrets never come back", all("value" not in x for x in b["settings"] if x["kind"] == "secret"))

# Interests, kept in kite with why each matters.
ids = {}
for name, why in (("Machine learning", "Faster inference at work"), ("Rust", "I write it daily")):
    s, b = call("POST", f"{KITE}/api/interests", {"name": name, "why": why}, ME)
    check(f"added interest {name}", s == 200 and b["why"] == why and b["on"], b)
    ids[name] = b["id"]
s, b = call("PUT", f"{KITE}/api/interests/{ids['Rust']}/watch-terms", {"terms": ["tokio"]}, ME)
check("there are no watch terms any more", s in (404, 405), b)

# A third interest, switched off.
s, bread = call("POST", f"{KITE}/api/interests", {"name": "Bread baking", "why": "weekends"}, ME)
check("added a third interest", s == 200 and bread["on"], bread)
s, b = call("PATCH", f"{KITE}/api/interests/{bread['id']}", {"on": False}, ME)
check("switched it off", s == 200 and b["on"] is False, b)
s, b = call("GET", f"{KITE}/api/interests", headers=ME)
on = {i["name"]: i["on"] for i in b["interests"]}
check("kite keeps all three", on == {"Machine learning": True, "Rust": True, "Bread baking": False}, b)
s, b = call("POST", f"{KITE}/api/interests/sync", None, ME)
check("there's no slate sync any more", s in (404, 405), b)
s, b = call("POST", f"{KITE}/api/interests", {"name": "Chess"}, ME)
check("an interest needs why it matters", s == 400 and "why" in b["error"]["message"], b)
order = [ids["Rust"], bread["id"], ids["Machine learning"]]
s, b = call("PUT", f"{KITE}/api/interests/order", {"ids": order}, ME)
check("ranked them by dragging", s == 200 and [i["id"] for i in b["interests"]] == order
      and [i["rank"] for i in b["interests"]] == [1, 2, 3], b)
err, out = mcp("tok-agent", "list_interests", {})
check("the agent sees them first-ranked first", not err and [i["name"] for i in out["interests"]] == ["Rust", "Machine learning"], out)
s, b = call("GET", f"{KITE}/api/feed/counts", headers=ME)
check("the sidebar shows only interests that are on", sorted(i["name"] for i in b["interests"]) == ["Machine learning", "Rust"], b)

# kite reaches only public addresses until you allow more, and the
# stand-in sites are on this machine.
s, src = call("POST", f"{KITE}/api/sources", {"kind": "rss", "name": "Inside", "config": {"url": f"{W}/feed.xml"}}, ME)
s, after = call("POST", f"{KITE}/api/sources/{src['id']}/run", None, ME)
check("a feed on a private address isn't read", s == 200 and not after["last"]["ok"]
      and "private address" in after["last"]["message"], after)
s, b = call("DELETE", f"{KITE}/api/sources/{src['id']}", None, ME)
check("removed it", s in (200, 204), b)
s, b = call("PATCH", f"{KITE}/api/settings", {"http.private_addresses": True}, ME)
check("private addresses allowed, for the stand-in sites", s == 200, b)

# Sources.
for body in ({"kind": "rss", "name": "Example blog", "config": {"url": f"{W}/feed.xml"}},
             {"kind": "hn_front"}, {"kind": "hn_search", "config": {"queries": "speculative decoding\ntokio"}},
             {"kind": "hf_papers"},
             {"kind": "bluesky", "name": "Bluesky", "config": {"follows": "@alice.example"}},
             {"kind": "youtube_search", "interests": [ids["Rust"]], "config": {"queries": ["tokio", "axum"]}}):
    s, src = call("POST", f"{KITE}/api/sources", body, ME)
    check(f"added source {body['kind']}", s in (200, 201), src)
    s, after = call("POST", f"{KITE}/api/sources/{src['id']}/run", None, ME)
    check(f"read {body['kind']}: {after.get('last', {}).get('message')}", s == 200 and after["last"]["ok"], after)
    if body["kind"] == "youtube_search":
        check("the YouTube search feeds only Rust", after["all_interests"] is False and after["interests"] == [ids["Rust"]], after)

s, feed = call("GET", f"{KITE}/api/feed?view=all&limit=100", headers=ME)
items = feed["items"]
check(f"the All feed has {len(items)} items", len(items) >= 8, feed)
check("a paper from Hugging Face is filed", any(i["kind"] == "hf_papers" for i in items))
s, srcs = call("GET", f"{KITE}/api/sources", headers=ME)
hf = next(x for x in srcs["sources"] if x["kind"] == "hf_papers")
s, only = call("GET", f"{KITE}/api/feed?view=all&source={hf['id']}", headers=ME)
check(f"All filtered to one source has {len(only['items'])} items, all its own",
      s == 200 and only["items"] and all(i["kind"] == "hf_papers" for i in only["items"]), only)
bs = [i for i in items if i["kind"] == "bluesky"]
check("Bluesky gave a post and kept its link to the blog once",
      [i["title"] for i in bs] == ["Notes on tokio's new scheduler"]
      and sum(i["url"] == "https://blog.example/1" for i in items) == 1, bs)
s, gone = call("GET", f"{KITE}/api/feed?view=hn", headers=ME)
check("per-source feeds are gone", s == 400, gone)
s, counts = call("GET", f"{KITE}/api/feed/counts", headers=ME)
check("counts per interest", s == 200 and len(counts["interests"]) == 2, counts)

# A scheduled agent analyzes over MCP, a batch at a time.
err, out = mcp("tok-kite-read", "next_batch", {})
check("a read-only token can't take a batch", err, out)
err, out = mcp("tok-agent", "list_interests", {})
check("agent lists interests over MCP", not err and len(out["interests"]) == 2, out)
err, batch = mcp("tok-agent", "next_batch", {"size": 5})
check(f"agent takes batch {batch.get('batch')} of {len(batch.get('items', []))} items", not err and batch["items"], batch)
analyses = [{"item": i["id"], "interest": n, "score": 9 if "rust" in i["title"].lower() or "tokio" in i["title"].lower() else 3,
             "summary": "Summary by the agent.", "why": "Agent's reason."} for i in batch["items"] for n in i["interests"]]
err, out = mcp("tok-agent", "save_analysis", {"batch": batch["batch"], "analyses": analyses})
check("agent saved the batch", not err, out)
err, out = mcp("tok-agent", "save_analysis", {"batch": batch["batch"], "analyses": analyses})
check("a batch saves once", err, out)
s, counts = call("GET", f"{KITE}/api/analysis", headers=ME)
check(f"{counts['analyzed']} analyzed, {counts['waiting']} waiting", s == 200 and counts["analyzed"] >= len(batch["items"]) and counts["taken"] == 0, counts)

# An agent fetches for kite: its source takes what it adds.
s, src = call("POST", f"{KITE}/api/sources", {"kind": "agent", "name": "Repo watcher", "all_interests": False,
                                               "interests": [ids["Rust"]], "every_minutes": 60}, ME)
check("added an agent source", s == 200 and src["kind"] == "agent", src)
s, b = call("POST", f"{KITE}/api/sources/{src['id']}/run", None, ME)
check("kite doesn't pull an agent's source", s == 400, b)
err, out = mcp("tok-agent", "list_sources", {})
check("agent sees the sources", not err and any(x["id"] == src["id"] for x in out["sources"]), out)
new = {"source": src["id"], "items": [{"link": "https://github.com/tokio-rs/axum/releases/tag/v9", "title": "axum v9 is out",
                                        "text": "A release of the Rust web framework."}]}
err, out = mcp("tok-kite-read", "add_items", new)
check("a read-only token can't add items", err, out)
err, out = mcp("tok-agent", "add_items", new)
check("agent added an item", not err and out["new"] == 1, out)
err, out = mcp("tok-agent", "add_items", new)
check("the same item twice is seen, not added", not err and out["new"] == 0 and out["seen"] == 1, out)
s, all_sources = call("GET", f"{KITE}/api/sources", headers=ME)
after = next(x for x in all_sources["sources"] if x["id"] == src["id"])
check(f"the agent source shows its last delivery: {after.get('last', {}).get('message')}", s == 200 and after["last"]["ok"] and after["late"] is False, after)
err, out = mcp("tok-agent", "list_items", {"interest": ids["Rust"], "kinds": ["agent"], "state": "all"})
check("the agent's item is filed under Rust", not err and [i["title"] for i in out["items"]] == ["axum v9 is out"], out)

# Sharing a link: it goes into Shared, not Saved, from the app or a phone's shortcut.
s, b = call("PATCH", f"{KITE}/api/settings", {"share.x_oembed_url": f"{W}/oembed"}, ME)
check("shared links may read the stand-in sites", s == 200, b)
link = {"url": f"{W}/pages/attention?utm_source=share"}
s, b = call("POST", f"{KITE}/api/shared", link, ME)
check("added a link from the app; it isn't saved", s == 200 and b["new"] and b["item"]["kind"] == "shared"
      and not b["item"]["saved"] and b["item"]["interests"], b)
check("kite read its page for the title and text", b["page"]["ok"] and b["item"]["title"] == "Attention notes"
      and b["item"]["text"] == "What we learned about attention.\n\nFused attention run twice as fast.", b)
shared = b["source"]
s, b = call("POST", f"{KITE}/api/shared", link, ME)
check("the same link again is kept once", s == 200 and not b["new"] and b["source"] == shared, b)
kernels = {"url": f"{W}/pages/kernels", "title": "Kernel notes"}
s, b = call("POST", f"{KITE}/api/shared", kernels, {"authorization": "Bearer tok-kite-read"})
check("a read-only token can't share a link", s == 403, b)
s, b = call("POST", f"{KITE}/api/shared", kernels, {"authorization": "Bearer tok-agent"})
check("a shortcut with a read-write token shares a link", s == 200 and b["new"] and b["source"] == shared, b)
check("its title is kept, and the page gives the text", b["item"]["title"] == "Kernel notes"
      and b["item"]["text"].startswith("What we learned about kernels."), b)
s, b = call("POST", f"{KITE}/api/shared", {"url": "https://x.com/tri_dao/status/1234"}, ME)
check("an X post's text comes from X's oEmbed", s == 200 and b["page"]["ok"] and b["item"]["title"] == "FlashAttention 4 is out"
      and b["item"]["text"] == "FlashAttention 4 is out\nIt's fast" and b["item"]["author"] == "Tri Dao", b)
s, b = call("POST", f"{KITE}/api/shared", {"url": "javascript:alert(1)"}, ME)
check("Shared takes web addresses only", s == 400, b)
s, b = call("POST", f"{KITE}/api/sources", {"kind": "shared", "name": "Another"}, ME)
check("Shared isn't added by hand", s == 400, b)
s, b = call("POST", f"{KITE}/api/sources/{shared}/run", None, ME)
check("kite doesn't pull Shared", s == 400, b)
s, all_sources = call("GET", f"{KITE}/api/sources", headers=ME)
mine = [x for x in all_sources["sources"] if x["kind"] == "shared"]
check("one Shared source, with its last link", len(mine) == 1 and mine[0]["name"] == "Shared"
      and mine[0]["last"]["message"] == "added a link", mine)
s, b = call("GET", f"{KITE}/api/feed?view=all&source={shared}", headers=ME)
check("Shared's page lists the three links", s == 200 and sorted(i["title"] for i in b["items"])
      == ["Attention notes", "FlashAttention 4 is out", "Kernel notes"], b)
s, saved = call("GET", f"{KITE}/api/feed?view=saved", headers=ME)
check("Saved doesn't have them", not any(i["kind"] == "shared" for i in saved["items"]), saved)

s, today = call("GET", f"{KITE}/api/feed?view=today", headers=ME)
w = today.get("waiting", {})
check(f"Today folds {w.get('count')} new items that wait, the next run takes them",
      s == 200 and w["count"] > 0 and w["why"] == "queued" and w["items"], w)

# The other way: kite scores through any OpenAI-compatible endpoint.
s, b = call("PATCH", f"{KITE}/api/settings", {"ideas.by": "api", "analysis.endpoint_url": f"{W}/llm/v1",
                                              "analysis.endpoint_key": "llm-key", "analysis.model": "any-model"}, ME)
check("switched scoring to an API", s == 200, b)
s, b = call("POST", f"{KITE}/api/analysis/run", None, ME)
check(f"kite analyzed through the API: {b.get('api', {}).get('last_run', {}).get('message')}",
      s == 200 and b["api"]["last_run"]["ok"] and b["waiting"] == 0, b)
s, today = call("GET", f"{KITE}/api/feed?view=today", headers=ME)
check(f"Today has {len(today['items'])} items that scored high enough", s == 200 and today["items"], today)
top = today["items"][0]
check("Today's items carry a summary", any(f.get("summary") for f in top["interests"]), top)
check("nothing waits under Today", today["waiting"]["count"] == 0, today["waiting"])

s, counts = call("GET", f"{KITE}/api/analysis", headers=ME)
check("nothing waits to be analyzed", s == 200 and counts["waiting"] == 0 and counts["analyzed"] > 0, counts)
s, b = call("POST", f"{KITE}/api/items/{top['id']}/analyze-again", None, ME)
check("sent one item back to be analyzed again", s == 200 and all(f["score"] is None for f in b["interests"]), b)
s, counts = call("GET", f"{KITE}/api/analysis", headers=ME)
check("it waits again", s == 200 and counts["waiting"] == 1, counts)
s, b = call("POST", f"{KITE}/api/analysis/run", None, ME)
check("and was analyzed again", s == 200 and b["waiting"] == 0, b)

# Marks.
s, b = call("PATCH", f"{KITE}/api/items/{top['id']}", {"feedback": 1, "saved": True}, ME)
check("thumbs up and save", s == 200 and b["feedback"] == 1 and b["saved"], b)
s, saved = call("GET", f"{KITE}/api/feed?view=saved", headers=ME)
check("it's in Saved", any(i["id"] == top["id"] for i in saved["items"]), saved)

# Ideas, made by kite through the API; they stay in kite.
s, b = call("POST", f"{KITE}/api/ideas/run", None, ME)
check("made ideas through the API", s == 200 and b["last_run"]["ok"], b)
s, ideas = call("GET", f"{KITE}/api/ideas?state=open", headers=ME)
check(f"{len(ideas['ideas'])} open ideas", s == 200 and ideas["ideas"], ideas)
idea = ideas["ideas"][0]
err, out = mcp("tok-agent", "save_ideas", {"ideas": [{"interest": idea["interest"]["id"], "title": "Twice",
                                                       "body": "", "items": []}]})
check("an agent's save_ideas is refused while kite makes ideas", err and "ideas.by" in str(out), out)
s, gone = call("POST", f"{KITE}/api/ideas/{idea['id']}/send", None, ME)
check("ideas stay in kite: there is no send", s in (404, 405), gone)
s, b = call("POST", f"{KITE}/api/ideas/{idea['id']}/dismiss", None, ME)
check("set an idea aside", s == 200 and b["dismissed_at"], b)

# Everything the app does also works over MCP.
err, out = mcp("tok-kite-read", "change_settings", {"changes": {"feed.today_hours": 30}})
check("a read-only token can't change settings", err and "read-only" in str(out), out)
err, out = mcp("tok-agent", "list_settings", {})
key = next(r for r in out["settings"] if r["key"] == "analysis.endpoint_key")
check("MCP shows the analysis key only as set", not err and key["set"] and "llm-key" not in json.dumps(out), key)
err, out = mcp("tok-agent", "change_settings", {"changes": {"analysis.endpoint_url": "https://elsewhere.example/v1"}})
key = next(r for r in out["settings"] if r["key"] == "analysis.endpoint_key")
check("a new API address over MCP clears the key", not err and not key["set"], key)
err, out = mcp("tok-agent", "add_interest", {"name": "Bazel", "why": "Builds at work"})
check("added an interest over MCP", not err and out["on"], out)
bazel = out["id"]
err, out = mcp("tok-agent", "list_interests", {"all": True})
ids = [bazel] + [i["id"] for i in out["interests"] if i["id"] != bazel]
err, out = mcp("tok-agent", "rank_interests", {"ids": ids})
check("ranked it first over MCP", not err and out["interests"][0]["id"] == bazel, out)
err, out = mcp("tok-agent", "remove_interest", {"id": bazel})
check("removed it over MCP", not err and out["removed"], out)
err, out = mcp("tok-agent", "read_feed", {"view": "saved"})
check("MCP reads Saved as the app does", not err and [i["id"] for i in out["items"]] == [i["id"] for i in saved["items"]], out)
err, out = mcp("tok-agent", "feed_counts", {})
check("MCP counts the feed", not err and out["saved"] >= 1, out)
err, out = mcp("tok-agent", "share_link", {"url": f"{W}/page", "title": "Shared over MCP", "text": "A note."})
check("shared a link over MCP", not err and out["item"]["title"] == "Shared over MCP" and not out["item"]["saved"], out)
err, out = mcp("tok-agent", "restore_idea", {"id": idea["id"]})
check("brought the idea back over MCP", not err and out["dismissed_at"] is None, out)
err, out = mcp("tok-agent", "analysis_status", {})
check("MCP shows how analysis stands", not err and "waiting" in out and "api" in out, out)

print(f"\n{passed} checks passed")
