# Link previews and embeds

A line that is one link to another site can be shown as more than a link:

- as a **preview**: a card with what the other site says about the page;
- as an **embed**: the video, the map or the player of that site, in a frame.

Put the caret in the link and choose **Show as preview** or **Show as embed** in the bar below it, or make the block with `/link preview` or
`/embed` and paste the link into it. **Show as link** in the menu of the block makes it a line of text again. The block stores the link and
nothing else.

With the keyboard: Escape chooses the block with the caret and the arrows the one above or below, Ctrl and Enter (Cmd on a Mac) leads into
the block that is chosen, to the card or to the button that shows the player. From there the Tab key goes through the block, into the frame
of the other site and out of it again, and Escape leads back to the text.

## A preview

The card has the title, the description, a picture and the name of the server that answered. Zettel has fetched them, once, when somebody
who may edit the page asked for it. **Whoever reads the page loads nothing from the other site**, the picture included: it is a file of this
server. The card is the link, and opens it in a tab of its own.

- Opening a page fetches nothing. Only a press does: **Show as preview**, **Fetch preview**, **Try again** or **Fetch again**.
- While the server is fetching, and when it could not, the block says so in words and stays a link that works.
- Where previews are turned off (`ZETTEL_LINK_PREVIEWS=off`) the block is its link and says that they are off. The menu of blocks does not
  offer one then.
- What the other site says is drawn as text. It is not searched for: search finds the address of the link, which is yours, and not the
  title of somebody else's page.

## An embed

Zettel shows something of five sites, and of no other:

| Site          | A link such as                                            | is shown as              |
| ------------- | --------------------------------------------------------- | ------------------------ |
| YouTube       | `https://www.youtube.com/watch?v=…`, `https://youtu.be/…` | the video                |
| Vimeo         | `https://vimeo.com/76979871`                              | the video                |
| OpenStreetMap | `https://www.openstreetmap.org/#map=15/52.37/4.89`        | the map around the place |
| Loom          | `https://www.loom.com/share/…`                            | the video                |
| Spotify       | `https://open.spotify.com/track/…`, an album, a show      | the player               |

**Nothing of the other site is loaded until you press the button of the block.** Until then the block is ours: the name of the site, the
link, a picture if this server has one of the link, and a sentence that says what a press does.

### What a press tells the other site

Your browser then loads the player from the other site. That site gets your internet address, as with every page that you open, and it
learns that you opened the player on this server: YouTube is told the address of the server, because it plays nothing otherwise, and never
the address of the page. The others are told nothing by Zettel, and a browser can still let a frame find out which site it stands on. If
you are signed in at that site in this browser, it may know you.

A press is yours, for this block, until you leave the page. It is not in the document and not kept in the browser: other readers see the
button until they press it themselves, and so do you the next time. **Stop showing** in the menu of the block takes the frame away again.
There is no "always show this site".

## What holds a frame

- **Its address.** The server has one table of the five sites. It reads an id or a place out of the link, letter by letter, and puts it
  behind the one address that the site has for its players. Nobody types the address of a frame, and none is stored. A link that the table
  does not know is a link.
- **The policy of the page.** The pages of Zettel name to the browser, for each site, the one address that its players begin with
  (`Content-Security-Policy`, `frame-src`). No other page can be in a frame, also not another page of these sites.
- **The sandbox.** The frame runs the scripts of its site as that site, and opens links in tabs of their own. It cannot take your tab
  elsewhere, send a form, open a dialog of the browser or start a download.
- **The tab that it opens.** A tab that a frame opens is a page of the other site like any other. Every answer of Zettel tells the browser
  that such a tab is to know nothing of the tab that it came from (`Cross-Origin-Opener-Policy: same-origin`). Without that, Firefox lets
  the new tab send yours to another address. Browsers heed this over `https` and on `localhost` only: on a server that is reached without
  encryption under another name, Firefox does not, and a tab that a player opens there can replace the page of Zettel in your tab with a
  page of its own choice. It still reads nothing of Zettel.
- **What it is allowed.** No frame gets the camera, the microphone, your place or the clipboard. A video may fill the screen. Vimeo and
  Spotify may play what is protected against copying: Vimeo plays nothing without that, and Spotify plays whole songs that way for a
  listener who is signed in there.

### What the browsers do with it

Tried with a page of our own, a site that the policy allows one path of, and another site, in the three engines that the browser tests use
(Chromium 161, Firefox 162, WebKit 27.2). `scripts/dev/frame-lab/lab.cjs` is that trial, and its first lines say how it is run.

| The frame                                                              | Chromium | Firefox  | WebKit   |
| ---------------------------------------------------------------------- | -------- | -------- | -------- |
| begins at the allowed path, or below it                                | loads    | loads    | loads    |
| begins at another path of the allowed site                             | refused  | refused  | refused  |
| begins at another site                                                 | refused  | refused  | refused  |
| goes to another path of its site by a script, a link or a refresh      | refused  | refused  | refused  |
| goes to another site by a script or a link                             | refused  | refused  | refused  |
| is sent on by its site to another site (a redirect)                    | refused  | refused  | refused  |
| is sent on by its site to **another path of the same site**            | loads    | loads    | loads    |
| goes on from there to a third path by a script                         | refused  | refused  | refused  |
| sends the whole tab elsewhere                                          | refused  | refused  | refused  |
| sends a form                                                           | not sent | not sent | not sent |
| opens a link in a new tab                                              | opens    | opens    | opens    |
| opens a tab by a script, and that tab sends the page's tab elsewhere   | refused  | **goes** | refused  |
| the same, where the page has `Cross-Origin-Opener-Policy: same-origin` | refused  | refused  | refused  |

So the policy holds the path where a frame begins and wherever the frame goes by itself. It does not hold the path when the site's own
server sends the frame on: a browser then looks at the site alone, in every engine. That is how browsers are meant to do it, so that a
page cannot find out where another site sends its visitors.

What keeps another page of these sites out of a frame in that one case is the site itself: its other pages (the start page, the page to
sign in) tell browsers that they must not stand in a frame of anybody else, and browsers obey. Zettel cannot hold that for them. The frame
still cannot take your tab anywhere, send a form, or read anything of the page around it.

The last two rows are why every answer of the server has that header. A frame may open tabs that are free of its sandbox, because a link in
a player ("watch it there") leads to a page that would not work inside one. Chromium and WebKit let such a tab move only a tab that opened
it itself. Firefox lets it move the tab around the frame that opened it, unless the page there has said that tabs opened from it know
nothing of it.

### The five sites, tried once

Each player in a page of Zettel, in a frame as Zettel makes it and with the policy of its pages, pressed once in each engine:

| Site          | Chromium          | Firefox                             | WebKit                       |
| ------------- | ----------------- | ----------------------------------- | ---------------------------- |
| YouTube       | plays             | plays                               | plays                        |
| Vimeo         | plays             | not in this build, see below        | not in this build, see below |
| OpenStreetMap | the map is there  | the map is there                    | the map is there             |
| Loom          | plays             | plays                               | plays                        |
| Spotify       | plays the preview | the player is there, nothing starts | plays the preview            |

Where a player did not play, it did not play either in a frame as the site itself says to make it, without our sandbox and policy: the
browsers of the tests lack what an installed browser has for protected and for some kinds of video. That is also so for the Chromium
without a window that the browser tests use by themselves, which plays neither YouTube nor Vimeo anywhere: the column is the whole
Chromium. Vimeo shows "Rights issue" in Chromium unless the frame may play what is protected, which is why it may. Nobody has tried a
video that fills the screen, or Spotify for a listener who is signed in there.

## For whoever runs the server

- `ZETTEL_EMBEDS=off`: no page shows a frame of another site, the policy names none, and such a block is its link and says so.
- `ZETTEL_LINK_PREVIEWS=off`: nobody can have a link fetched. Previews that are there stay.
- [configuration.md](configuration.md#what-comes-from-other-sites) has both, and what the server reaches when it fetches.
- A proxy must not take away or replace `Content-Security-Policy` on the pages of Zettel: it is what names the five addresses.

## Elsewhere

- **On a public page**, somebody without an account sees a preview as the card, with what was fetched for the people who write the page.
  Nothing is fetched because a visitor reads. An embed is its link there, and no frame.
- **In an older version** of a page both are their link.
- **In an export**, both are a link: `[https://example.org/trip](https://example.org/trip "preview")` in Markdown, with `"embed"` for an
  embed, and Zettel knows the block again by that word. No picture of the other site and no frame is in an export.
- **Programs** that write pages (the API, an AI client) write both with the link alone.
