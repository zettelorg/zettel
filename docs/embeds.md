# Link previews and embeds

A line that is one link to another site can be shown as more than a link:

- as a **preview**: a card with what the other site says about the page;
- as an **embed**: the video, the map or the player of that site, in a frame.

Put the caret in the link and choose **Show as preview** or **Show as embed** in the bar below it, or make the block with `/link preview` or
`/embed` and paste the link into it. **Show as link** in the menu of the block makes it a line of text again. The block is the line that
it was: the words that you gave the link, how they look and the comments on them stay, whatever it is shown as, and come back with **Show
as link**. Nothing else is stored.

With the keyboard: Escape chooses the block with the caret and the arrows the one above or below, Ctrl and Enter (Cmd on a Mac) leads into
the block that is chosen, to the card, to the button that shows the player, or to the room of a player that is shown. From there the Tab
key goes through the block and into the frame of the other site, and Escape leads back to the text. Inside the frame the keys are the other
site's: Zettel hears none of them, the Escape key included. Most players let the Tab key leave them again, and a press anywhere else on the
page always leads out.

## A preview

The card has the title, the description and a picture. Below them it names the host that the link leads to, and the server that
answered if the link was sent on to another one: whoever holds the first address decides where it leads tomorrow. Whose a name is stands
at its end: `accounts.example.com.sign-in.other.example` is a name of `other.example`. So a name that is longer than the card has room for
is cut off at its beginning, where its letters fade out, and its end is always there. Pointing at it shows all of it. Zettel has fetched all
of it, once, when somebody who may edit the page asked for it. **Whoever reads the page loads nothing from the other site**, the picture included: it is a file of this
server. The card is the link, and opens it in a tab of its own.

- Opening a page fetches nothing. Only a press does: **Show as preview**, **Show as embed** (for the picture of the block, where the server
  knows nothing of the link yet), **Fetch preview**, **Try again** or **Fetch again**.
- While the server is fetching, and when it could not, the block says so in words and stays a link that works.
- Where previews are turned off (`ZETTEL_LINK_PREVIEWS=off`) the block is its link and says that they are off. The menu of blocks does not
  offer one then.
- What the other site says is drawn as text. It is not searched for: search finds the words that you gave the link, which are yours, and
  not the title of somebody else's page.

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

A press is yours, for this block, for as long as the block is on the page and until you leave the page: a block that was deleted and comes
back, with an undo or because a program writes it again, has its button again. It is not in the document and not kept in the browser: other
readers see the button until they press it themselves, and so do you the next time. **Stop showing** in the menu of the block takes the
frame away again. There is no "always show this site".

### The keyboard stays yours

What you type into the text goes to the text. A player has the keyboard only after you went into it. There are three ways in: the press
that shows the player, a press in it, and the Tab key. A press anywhere else on the page leads out. **While you are in a player, a ring is
drawn around it**: what you type then is the player's.

Zettel never hands the keyboard to a frame: after the press that shows a player it is in the room around the frame, which is Zettel's. But a
script in a frame can take the keyboard by itself, and no rule of a frame forbids that: in Firefox at any time, in Chromium and WebKit once
you have pressed anything in the frame. So Zettel looks each time the frame takes the keyboard from the page. If you were elsewhere on the
page, the player is closed at once, the keyboard goes back to where it was, or into the text of the page if it was nowhere, and the block
says why. You can show the player again. If you were in the player, it keeps the keyboard. So in Firefox a player can have it from the press
that shows it, without another press of yours, until you go elsewhere on the page.

A page is told nothing when one frame takes the keyboard from another. So **a page shows one player at a time**: the press that shows a
second one makes the first the card that it was, with its button. A press on an HTML block to use it does the same to the player that is
shown. No frame of another site ever stands beside the one that you type in.

Zettel cannot see a press inside the frame of another site, and the mouse resting over a player says nothing, because it rests there while
you type. So after you were elsewhere on the page, **the first press on a player is Zettel's and says that you mean the player; the next
one is the player's**. With a mouse, by touch and with a screen reader it is the same. It costs nothing right after the press that showed
the player, and nothing with the Tab key.

## What holds a frame

- **Its address.** The server has one table of the five sites. It reads an id or a place out of the link, letter by letter, and puts it
  behind the one address that the site has for its players. Nobody types the address of a frame, and none is stored. A link that the table
  does not know is a link.
- **The policy of the page.** The pages of Zettel name to the browser, for each site, the one address that its players begin with
  (`Content-Security-Policy`, `frame-src`). No page of any other site can be in a frame, and another page of these sites only if the site's
  own server sends the frame on to it (the table below).
- **The sandbox.** The frame runs the scripts of its site as that site, and opens links in tabs of their own. It cannot take your tab to
  an address of its choice, send a form, open a dialog of the browser or start a download. It can send your tab **one step back in its
  history**, to the page that you were on before, in Firefox and in WebKit (Safari), with no press: Chromium refuses that. A page cannot
  tell such a step from your own Back button in every browser, so Zettel does not hold it. The Forward button leads back, and the player
  has to be asked for again there.
- **The tab that it opens.** A tab that a frame opens is a page of the other site like any other. Every answer of Zettel tells the browser
  that such a tab is to know nothing of the tab that it came from (`Cross-Origin-Opener-Policy: same-origin`). Without that, Firefox lets
  the new tab send yours to another address. The header is on every answer, and it has a price: a link to this server that somebody
  presses inside a frame of another site which is sandboxed without `allow-popups-to-escape-sandbox` opens an empty tab.
- **A server without https.** Browsers heed that header over `https` and on `localhost` only. Where Zettel is reached without encryption
  under another name, nothing would keep a tab that a player opens from your tab. So there **a player opens no tab at all**: its own "Watch
  on …" does nothing, and the block has a link of ours to the address beside the player, which opens it in a tab that knows nothing of
  yours.
- **The desktop app.** It has no tabs, and opens an address in the browser of your system only for a link that you pressed on the page
  itself, never for something inside a frame ([desktop.md](desktop.md)). So a player opens no tab there either, and the block has the
  same link of ours beside it.
- **What it is allowed.** No frame gets the camera, the microphone or your place. None reads the clipboard in Chromium and WebKit; Firefox
  asks you first, and a player reads it there only if you agree. A player that you have pressed can **write** to the clipboard, in every
  browser: what you paste after using a player may be its text. A video may fill the screen. Vimeo and
  Spotify may play what is protected against copying: Vimeo plays nothing without that, and Spotify plays whole songs that way for a
  listener who is signed in there.

### What the browsers do with it

Tried with a page of our own, a site that the policy allows one path of, and another site, in the three engines that the browser tests use
(Chromium 161, Firefox 162, WebKit 27.2). `scripts/dev/frame-lab/lab.cjs` is that trial, and its first lines say how it is run.

| The frame                                                               | Chromium  | Firefox   | WebKit    |
| ----------------------------------------------------------------------- | --------- | --------- | --------- |
| begins at the allowed path, or below it                                 | loads     | loads     | loads     |
| begins at another path of the allowed site                              | refused   | refused   | refused   |
| begins at another site                                                  | refused   | refused   | refused   |
| goes to another path of its site by a script, a link or a refresh       | refused   | refused   | refused   |
| goes to another site by a script or a link                              | refused   | refused   | refused   |
| is sent on by its site to another site (a redirect)                     | refused   | refused   | refused   |
| is sent on by its site to **another path of the same site**             | loads     | loads     | loads     |
| goes on from there to a third path by a script                          | refused   | refused   | refused   |
| sends the whole tab to an address of its choice                         | refused   | refused   | refused   |
| sends the whole tab one step back in its history, with no press         | refused   | **goes**  | **goes**  |
| takes the keyboard before anybody pressed in it                         | refused   | **takes** | refused   |
| takes the keyboard after one press in it, while the reader is elsewhere | **takes** | **takes** | **takes** |
| the same with no new press, after its frame was drawn anew              | refused   | **takes** | **takes** |
| writes the clipboard after one press in it                              | writes    | writes    | writes    |
| reads the clipboard                                                     | refused   | asks you  | refused   |
| sends a form                                                            | not sent  | not sent  | not sent  |
| opens a link in a new tab                                               | opens     | opens     | opens     |
| opens a tab by a script, and that tab sends the page's tab elsewhere    | refused   | **goes**  | refused   |
| the same, where the page has `Cross-Origin-Opener-Policy: same-origin`  | refused   | refused   | refused   |

The rows about the keyboard, the history and the clipboard were tried with players of the same kind in pages of their own. The browser
tests hold the first four of them in each engine (`web/e2e/embeds-keys.ts`, `web/e2e/embeds-anew.ts`), so a browser that changes its mind
is noticed.

A player plays on while other blocks are moved across it, by you or by somebody else, and while its own block is moved. Only when more than
fifty blocks are moved across it at once does it start over: its frame is drawn anew then.

So the policy holds the path where a frame begins and wherever the frame goes by itself. It does not hold the path when the site's own
server sends the frame on: a browser then looks at the site alone, in every engine. That is how browsers are meant to do it, so that a
page cannot find out where another site sends its visitors.

What keeps another page of these sites out of a frame in that one case is the site itself: its other pages (the start page, the page to
sign in) tell browsers that they must not stand in a frame of anybody else, and browsers obey. Zettel cannot hold that for them. The frame
still cannot take your tab to an address of its choice, send a form, or read anything of the page around it.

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
- `ZETTEL_LINK_PREVIEWS=off`: nobody can have a link fetched, and nobody is shown a preview that is stored: such a block is its link, in
  the editor and on a public page alike. Nobody is given its picture either, and the API and a program with a token get an empty list
  of previews for every page. Nothing is removed for that: what is stored stays, and is shown again when previews are turned on.
- [configuration.md](configuration.md#what-comes-from-other-sites) has both, and what the server reaches when it fetches.
- A proxy must not take away or replace `Content-Security-Policy` on the pages of Zettel: it is what names the five addresses.

## Elsewhere

- **On a public page**, somebody without an account sees a preview as the card, with what was fetched for the people who write the page.
  Nothing is fetched because a visitor reads. A link of which nothing was fetched is its line there, with your words. **An embed is what you
  see**: the button and the words about what a press tells the other site, and the player after that press. Each visitor presses for
  themselves, a page shows one player at a time, and one that takes the keyboard is closed. The other site learns no more of a visitor
  than of you: YouTube gets the address of the server, and none gets that of the page, which is what opens it.
- **In an older version** of a page both are their line, with the words of the link. A version that is brought back has them again.
- **In an export**, both are a link with its words: `[Our plan for June](https://example.org/trip "preview")` in Markdown, with `"embed"`
  for an embed, and Zettel knows the block again by that word, whatever case it is written in. Markdown from elsewhere with such a title is
  read the same way. No picture of the other site and no frame is in an export.
- **Programs** that write pages (the API, an AI client) read and write both as a line of text whose one link is the address. A line that
  is more or less than one link to the web is a paragraph.
