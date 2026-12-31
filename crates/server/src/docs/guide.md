The HTTP API of Zettel. The web app, the command line `ztl` and AI assistants use nothing else.

### Get a token

In Zettel: **Settings → API tokens → New token**. Its scope says what it may do: `read`, `write` (pages), `full` (also shares, and deletes for good) or `admin`
(also people and groups). It works in one workspace, in your name and with your permissions. Send it with every request:

```sh
export TOKEN=ztl_pat_…
curl {server}/api/token -H "Authorization: Bearer $TOKEN"
```

### Read and write

```sh
# What is there: spaces, and the pages in them.
curl {server}/api/page-tree -H "Authorization: Bearer $TOKEN"
# The text of a page, as Markdown.
curl {server}/api/pages/PAGE/markdown -H "Authorization: Bearer $TOKEN"
# A line at its end.
curl -X PUT {server}/api/pages/PAGE/markdown -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" -d '{"mode": "append", "markdown": "- eggs"}'
```

**Without the workspace.** A token is for one workspace, so it can leave that out: `/api/pages/…` is `/api/workspaces/{workspace_id}/pages/…`, and so with every
address below a workspace. Everybody else has to say it.

**Ids** are read with hyphens and without, and answered with them. In a body and in a query the address of a page in the app does as well, but not in a
path. Only the id at its end is read: which server it names is not looked at.

**Requests are read strictly.** A name that a route does not have is refused, with the one that was probably meant. `null` says the same as leaving a field out,
unless the field has to be there. **Answers may gain fields and words**: pass over what you do not know.

### Long lists

An answer with a `next` is one part of a list. Send that value back as `after`, until `next` is `null`.

### When something is refused

```json
{
  "code": "bad_request",
  "message": "`titel` is not known here, did you mean `title`? …",
  "field": "titel",
  "made": null
}
```

Go by `code`: the words of `message` can change. `field` is the part of the request to change, and `bad_request` always has one. What you cannot see is
`not_found`, like what does not exist. A `forbidden` about the scope of your token names the one that it takes.

`429` and `503` pass by themselves: wait for as many seconds as the header `Retry-After` says, and send the same again, under the
same `Change-Key`. The change was not made, but files that came along can be on the page already. The answer names them then, and with
the same key they are not put there twice.

### Make a change once

Send a new random UUID as `Change-Key` with every change, and the same one if you send that request again. After `504`, or if no answer came, do so: the change is
made if it was not, and `already_done` says that it was. Its `made` is what it made.
