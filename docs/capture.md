# Quick capture

`/capture` on your server is a small screen for a thought that should not wait: a title, a text, and Save. What you save is a new page in **your
private space**, which nobody else can open. Put the address in your bookmarks: the icon of the installed app opens Zettel itself.

## Write one

- The cursor is in the text when the screen opens. **Ctrl+Enter** (Cmd+Enter on a Mac) saves, and **Escape** leaves for the app.
- The title is optional. Without one, the first line of the text is the title, and stays in the text.
- The text is plain: every line becomes a paragraph, and an empty line is left out. Nothing is read as Markdown, so `# Monday` stays `# Monday`.
  Open the page to give it headings, lists and everything else.
- "Saved" is said once the server has the page, with a link that opens it. The fields are empty then, for the next note.

## Where it goes

Always to your private space. If you are in one workspace, there is nothing to choose. If you are in several, a note goes to the one that the
last note went to, or else to the one that you used last, and a list on the screen lets you choose another.

A guest has no private space, and is told so on the screen. So is anybody else without one in the workspace that is chosen. Nothing is saved
elsewhere instead.

## What is not lost

What you type is kept in the browser as you type it, so a reload or a closed window takes nothing away. It is one draft for the browser, and it is
erased when you sign out.

When the server does not take a note, the screen says so plainly and keeps it:

- "Not saved." with the reason: nothing was made. Save again when the reason is gone.
- "The page was made, but its text may not be in it yet.": the title is fixed now, and Save puts the text into that same page. No second page is
  made. If the text is there after all, Save only says so. You can change the text before you save again: the page gets it as it is then. If
  you have written something else in that page itself meanwhile, it is left as it is, and the next Save makes a new page. The screen says the
  same when you come back to it later.
- "We don't know if this went through.": no answer came. Save again soon, without changing the note: if the page is there after all,
  the note goes into that one and is not there twice.
- "Not saved again.": it is longer ago that you saved this note, and a page was made for it then. Look at that page first. If
  you save once more, there is a second one. That is so as well if you have changed the title or the first line meanwhile.

## Limits

A note is as large as a page may be: 20,000 paragraphs, and 8 MiB as it is sent. A text over either is not sent, and the screen says so. With too
many paragraphs it also says how many there are.
