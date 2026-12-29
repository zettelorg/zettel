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

Somebody who reads a page by a public link, without an account, sees the source of a block as code. Nothing of it is drawn for them. A diagram
is its source there, too.

## Never type a password into one

A block can look like anything inside its box, also like a page that asks for your password. Whoever may edit the page can change its source. The
box always has the word "HTML" over it, which stays in sight, and it is never as high as the window. What you type into a field of a block goes
nowhere, but do not type a password into one.

## Behind a proxy

A block stands on the page `/sandbox/still`, and the headers of that page are what holds it in. A proxy must not take away or replace
`Content-Security-Policy` there.
