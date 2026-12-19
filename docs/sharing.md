# Sharing links to kite

A link you share goes into **Shared**, a source of its own, not into
Saved. kite reads the page for its title and text (an X post's text comes
from X's oEmbed endpoint), files it under every interest that's on, and
analyzes it like anything a source finds. Save it from Today or All if
you want to keep it.

Every way in ends at one of two places:

- `https://<your kite>/share?url=…&title=…` opens kite with the link
  filled in, and adds it when you press **Add**. It uses your normal
  sign-in, so it needs nothing else.
- `POST https://<your kite>/api/shared` with `{"url": "…", "title": "…",
  "text": "…"}` (title and text optional) adds it at once. It needs a
  caller that can write: your signed-in browser, or a read-write token.

## In kite

**Sources**, **Add link**, or **Add link** on Shared's own page.

## Android

Open kite in Chrome and add it to your Home Screen (menu, **Add to Home
screen** or **Install app**). kite then shows in the share sheet: share
a page to kite, check it, press **Add**. Many apps send the address inside
the text; kite finds it there.

## A computer

Open **Sources**, then **Shared**. Under **Share from anywhere**, drag
**Add to kite** to your bookmarks bar. On any page, press it: kite opens
in a new tab with that page filled in.

## iPhone and iPad

iOS doesn't let a Home Screen web app join the share sheet, so a shortcut
does it. Make one of these in the Shortcuts app.

### Open kite to add it (no token)

1. New shortcut. In its details, turn on **Show in Share Sheet** and set
   it to receive **URLs** and **Safari web pages**.
2. Add **Open URLs** and set it to `https://<your kite>/share?url=`
   followed by **Shortcut Input**.
3. Name it "Add to kite".

Sharing a page runs it: kite opens in Safari with the link filled in;
press **Add**. Safari needs to be signed in to your login service.

### Add it without opening kite (a token)

1. In your login service, make a **read-write** token for kite. Keep it
   in the shortcut only.
2. New shortcut, **Show in Share Sheet**, receiving **URLs** and **Safari
   web pages**.
3. Add **Get Contents of URL**:
   - URL: `https://<your kite>/api/shared`
   - Method: **POST**
   - Headers: `Authorization` = `Bearer <the token>`
   - Request Body: **JSON**, with one field `url` (Text) =
     **Shortcut Input**
4. Add **Get Dictionary Value** for `item`, then **Get Dictionary Value**
   for `title` of that, and **Show Notification** with it, so you see what
   kite stored.

A read-only token gets "this token is read-only". The answer's `page`
says whether kite could read the page, and why not when it couldn't.

## Settings

**Settings**, **kite**, **Shared links**:

- **Read shared pages** (`share.read_pages`): on by default.
- **X oEmbed address** (`share.x_oembed_url`): X's free endpoint, which
  needs no key. Empty keeps X posts as links only. kite never reads x.com
  itself.
- **Most of a page to read** (`share.page_kb`).
- **Reach private addresses** (`http.private_addresses`, under
  **Network**): off, so a shared link, or a redirect from it, can't make
  kite reach inside the network it runs on. It covers everything kite
  fetches, feeds and sources too.
