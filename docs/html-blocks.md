# HTML blocks

A block can show HTML: `/html` makes one, and a fence with `html preview` behind it does so in Markdown. Styles in it work at once.
**Scripts in it run only after you have said yes to them.** Whoever may edit the page can change its source, so everybody else would run what
somebody else wrote. This is what holds a block in, and what does not.

## The question

Until you say yes, a block shows its HTML and nothing in it runs or connects to anything. Your yes is about exactly the source that you see: when
anybody changes it, also you, the block goes back to that and asks again. It is kept in this browser, for this block on this page, until you sign
out. "Stop its scripts" in the menu of the block takes it back.

A yes is lost when the scripts do what they must not: when they keep the page busy, when they take the keyboard, and when the page stops or
is closed by force while they run. The block asks again then, and says which of these it was.

After your yes a script can go from place to place in its own block, and each of those is a step for the Back button. A browser keeps only so many
steps, and a script can fill them all. Back may then not lead out of the page any more, however often you press it.

What a script could do with what it learns differs between browsers, and the question says it for yours:

|                                            | A script can connect to nothing | A script can make a connection                                              |
| ------------------------------------------ | ------------------------------- | --------------------------------------------------------------------------- |
| Seen in the tests with                     | Chromium 161                    | Firefox 162, WebKit 27.2, which is Safari's engine                          |
| After your yes, whoever wrote it can learn | nothing                         | that you looked at the block, from which address, and what you type into it |

A web page cannot forbid a script two kinds of connection: directly to another browser, and an empty one that is only opened. Browsers that know the
header `Connection-Allowlist` forbid both. Zettel does not go by the name of your browser. It asks it, by trying both on an empty page.

## What a block cannot do, in any browser

- Read or change the page around it, other pages, your account, or anything else in Zettel.
- Load anything: no pictures, scripts, fonts or data from the internet or from Zettel. Pictures can be written out in the source, as `data:`.
  A source that uses jQuery gets it from Zettel.
- Get what you type into the page. The keys go into a block only after you have pressed the button that lies over it, and Escape always
  leads back to the text. A block that takes the keyboard by itself is ended at that moment.
- Change what you have copied. What you copy inside a block yourself is what the block gives you.
- Open a window, send a form, save a file, ask a question, lead you to another page or back to the one before, or use the camera or the microphone.
  Links in a block lead nowhere, but for those to a place in the block.
- Hear what another block says. It can find out how many blocks there are on the page.

## What a block can do

- **Look like anything inside its box,** also like a page that asks for your password. The box always has the word "HTML" over it, which
  stays in sight, and is never as high as the window. Never type a password into one.
- Add steps to what the Back button goes through, after your yes.
- Make the page slow after your yes, or stop it. A script that keeps sending things to the page is ended by itself, and the block says so.
  "Stop its scripts" ends any other.

## When a block has stopped the page

A script without an end can stop the whole page, and nothing that Zettel does ends it then. Firefox 162 and WebKit 27.2 run a block on the same
thread as the page around it, so the page stands still for as long as the script goes on. Chromium 161 on a desktop gave a block a process of its
own when it was tried, and the page stayed usable. Do not count on that: the browser decides it, and Zettel does not ask.

Close the tab, or let the browser end it, and open the page again: the scripts of that block do not start by themselves then, in whatever tab. Your
yes is gone, and the block says why when it asks again. Repair its source, or leave it as it is. You are also asked again after a browser or a machine
has gone down while a block was running, since Zettel cannot know why.

## Behind a proxy

The headers of `/sandbox/` are what holds a block in. A proxy must not take away or replace `Content-Security-Policy` or `Connection-Allowlist`
there.
