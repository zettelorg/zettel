# HTML blocks

A block can show HTML: `/html` makes one, and a fence with `html preview` behind it does so in Markdown. It shows the markup and its styles as
a page would. **Nothing in it runs, and nothing in it connects to anything.** A block whose source has scripts says so: "This block has scripts.
They do not run." There is no way to let them.

## What a block shows

- Markup and the styles that are written in the source, with what a page does without a script: `<details>`, `:hover`, animations in CSS, fields
  to type into.
- Pictures and fonts that are written out in the source, as `data:`. Nothing is loaded from the internet or from Zettel.
- Links to a place in the block itself. Every other link leads nowhere, and a form is sent to nobody. No press in a block opens a window or
  saves a file, whatever key you hold with it.

A block cannot read or change the page around it, other pages or your account. It gets no key that you type into the page: the keys go into a
block only after you have pressed the button that lies over it, and Escape leads back to the text. A source cannot name a key of its own
(`accesskey`) that would take the keyboard there. That press also closes the player of another site that the page shows, if it shows one,
so that nothing with a script of its own is beside what you type ([embeds.md](embeds.md#the-keyboard-stays-yours)).

## On a public page

Somebody who reads a page by a public link, without an account, sees a block as you see it: what it shows, in the same box with the word
"HTML" over it. A diagram is its picture there, too. Nobody can change a block there, or look at its source.

A diagram is drawn by the browser of whoever reads it, beside the page and never in it, so the page answers while a diagram is drawn. A source can
be written so that drawing it takes minutes. Such a diagram is given up after a few seconds: the reader sees its source and the line "This diagram
takes too long to draw.", and the diagrams after it are drawn as usual. "Try again" draws it once more, for a diagram that is only large, on a
machine that was busy. That is the same in the editor.

Code gets its colours in the same way on a public page and in an older version: beside the page. It is there at once, as it was typed, and its
colours come a moment later. Code that is longer than 20,000 characters, that takes too long to read, or that would be many thousands of coloured
pieces, stays as it was typed, and a line above it says why. Up to that length, the editor still colours such code for whoever writes it, so a
reader can see a block plain that its writer sees in colours.

Only code that is near the screen is read for its colours, in the editor as well, and a block that has them keeps them. So a page with hundreds of
large blocks opens as fast as any other. On paper, code that you have not scrolled to is plain.

Where code has 400 signs or more in a row, such as `-` or `=`, two signs like `=>` are not drawn as one in it for
whoever only reads, because that can take a browser seconds. In the editor no signs are.

An older version of a page shows both in the same way. Where it is compared with another version, a block or a diagram that is not the same in
both is its source, before and after, so that you see what changed in it. A button under each shows what it shows.

The same rules hold for such a reader, whether they have an account on this server or not, and whether they are signed in or not:

- Nothing in the block runs.
- It cannot read or change the page around it, and it cannot tell who reads it. It gets neither the session of a reader who is signed in nor
  anything that the browser keeps for this server.
- It asks the network for nothing: no picture or font of another site, and none of this server.
- A link in it leads nowhere, and a form in it is sent to nobody. No press in it takes the reader to another page.
- The keys go into it only after the reader has pressed the button that lies over it, and Escape leads back.

One thing is true on a public page as everywhere, and matters more there. Inside its box a block can look like anything, also like a form of this
site that asks for a password, and on a public page that is the box of a stranger under the address of your server. What a reader types into
such a form stays in the box and is gone with the page: the form cannot be sent, nothing in the block can read what was typed, and nothing can
carry it out. What the form can do is ask in words, for a password to be sent somewhere else, or for a number to be called. Over every public
page stands that somebody shared it and that they wrote it, not this site, and over the box stands "HTML".

## Never type a password into one

A block can look like anything inside its box, also like a page that asks for your password. Whoever may edit the page can change its source. The
box always has the word "HTML" over it, which stays in sight, and it is never as high as the window. What you type into a field of a block goes
nowhere, but do not type a password into one.

## Behind a proxy

A block stands on the page `/sandbox/still`, and the headers of that page are what holds it in. A proxy must not take away or replace
`Content-Security-Policy` there.
