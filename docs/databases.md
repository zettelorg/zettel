# Properties and databases

A page can have more than a text: a status, a date, a number, people. These are its **properties**. A **database** is a page whose
subpages are its rows, with a column for each property, so that all of them can be filtered, sorted and grouped.

How they look in the app is in [tables.md](tables.md). What this page describes is there for programs: over the API, for AI assistants and
with `ztl`.

## Properties

| Kind           | What a request says                                                                  |
| -------------- | ------------------------------------------------------------------------------------ |
| `text`         | `"Ask Ana first"`, at most 2,000 characters, also on several lines                   |
| `number`       | `2.5`                                                                                |
| `checkbox`     | `true` or `false`; one that was never touched is `false`                             |
| `date`         | `"2026-05-01"`, or `"2026-05-01/2026-05-03"` for all days from the first to the last |
| `select`       | the name of one of its options, `"Doing"`, or its id                                 |
| `multi_select` | names or ids of options, `["Garden", "House"]`                                       |
| `person`       | people of the workspace: `["me"]`, email addresses, whole names or ids               |
| `relation`     | other pages, by their ids or addresses                                               |
| `url`          | `"https://example.org"`                                                              |

`""` takes a value away, and `[]` does the same for what holds several.

**A property has a home.** One of the workspace can be used on every page, and every member knows its name. One of a database
belongs to that database: its rows have values of it, and only whoever can open the database, or a page with a value of it, knows
that it is there. The tags of the workspace are a property as well, called `Tags`, which a database can show as a column.

Name a property by its name, whatever its case and its accents, or by its id. In a database its columns come first, then the
properties of the workspace.

```sh
curl -X PATCH "$ZETTEL/api/pages/$PAGE/properties" -H "Authorization: Bearer $TOKEN" --json '{
  "values": { "Status": "Doing", "Due": "2026-05-01", "Who": ["me"] },
  "add": { "Kind": "Garden" }
}'
```

- All of it is changed, or nothing is. The error says which property is wrong, and what it takes.
- `values` says the whole of a value. `add` and `remove` say only what comes and goes, for what holds several: two people who
  change the same cell both keep their change.
- The answer has `was`: what was there before, with `expected`, what the change made of it. Sent back as it is, it undoes the change,
  and is refused with `value_changed` if somebody has written something else since. Send `expected` yourself to replace only what you
  have read.
- What you have taken out of a value you can put back for 30 days, also if you cannot see it any more: a page in the trash, somebody who
  has left, or, for a guest, people whom only the page has named. Whatever else you cannot see is refused, whether it is there or not.
- Of a relation, a page that you cannot open is never named. `has_hidden` says that there are some, and they stay whatever you change.
- A changed value is an edit of its page: the page says when and by whom. A tag is none.

A page has values of the columns of the database that it is a row of, of the properties of the workspace, and of whatever it has a value
of already. So a page that is moved out of its database keeps its values, and no other page can get one there.

`get_property` reads one property by its id. Whoever changes a property, an option, a view or the place of a column gets `was` as well,
which undoes that.

Whoever deletes a property takes it off every page, also off those that they cannot see, so that takes full access to its database, or an
admin for one of the workspace. For 30 days `restore_property` brings it back with every value. The same goes for an option and
`restore_option`: a page that has another option of a `select` by then keeps that one. `get_database` and `list_properties` have the
properties that can be brought back in `deleted`, and `get_property` the options in `deleted_options`. The log of the workspace says who
has deleted what.

## Databases

This makes one with its columns, and a row:

```sh
curl "$ZETTEL/api/databases" -H "Authorization: Bearer $TOKEN" --json '{
  "title": "Tasks", "parent_page_id": "…",
  "columns": [
    { "name": "Status", "kind": "select", "options": ["To do", "Doing", "Done"] },
    { "name": "Due", "kind": "date" }
  ]
}'
curl "$ZETTEL/api/databases/$DATABASE/rows" -H "Authorization: Bearer $TOKEN" --json '{
  "title": "Order seeds", "values": { "Status": "To do", "Due": "2026-05-01" }
}'
```

Each row is a page: it has a text, files, comments and access of its own, and whatever is made below a database or moved there is one
of its rows. `change_page_to_database` makes a database of a page that is there. A copy of a database is one of its own, with columns,
options, views and rows that nobody shares with the original.

### Asking for rows

`search_rows` finds them, by filters of your own or as a view shows them:

```json
{
  "filters": [
    { "property": "Status", "is": "any_of", "value": ["To do", "Doing"] },
    { "property": "Due", "is": "within", "value": "today/today+7" },
    { "field": "title", "is": "contains", "value": "seed" }
  ],
  "sorts": [{ "property": "Due" }, { "field": "title", "direction": "descending" }]
}
```

| Of                                         | `is` can be                                                                                   |
| ------------------------------------------ | --------------------------------------------------------------------------------------------- |
| a text, an address, the title              | `contains`, `lacks`, `exactly`, `not`, `empty`, `filled`: case and accents make no difference |
| a number                                   | `exactly`, `not`, `below`, `at_most`, `above`, `at_least`, `empty`, `filled`                  |
| a checkbox                                 | `exactly`, `not`                                                                              |
| a date, `created_at`, `updated_at`         | `exactly`, `not`, `before`, `after`, `within`, `empty`, `filled`                              |
| options, tags, people, pages, `created_by` | `any_of`, `none_of`, `exactly`, `not`, `empty`, `filled`; `me` is whoever asks                |

- `not`, `lacks` and `none_of` are true for a row that has no value. Several days are on each of them, before a day if they end before
  it, and after one if they begin after it.
- `today`, `today+7` and `today-7` move with the calendar. `today` in the request says which day it is for whoever asks; without it,
  it is the day in UTC. `created_at` and `updated_at` are days in UTC.
- A row has to fit all `filters`, or any one of them with `"fits": "any"`. `filter_groups` are filters in brackets, each group with a
  `fits` of its own. There is no group in a group.
- Rows without a value come last, whichever the direction. Without `sorts` they are in the order that people gave them by hand.
- `count` says how many rows there are in all. `next` goes in `after` for the next part: with the same filters, sorts and group.
- A row that you cannot open is not there, in no list and in no count.

With `group_by`, a select, a person or a checkbox, the answer has the first 25 rows of each of the first 40 groups, each row with
its `group`, and `groups` has every group with its `count`, its `value` and its own `next`. For more of one, send its `group`, and its
`next` as `after`.

A calendar asks with `date_property`, `from` and `to`. Its rows are in no groups: every row that touches one of the days is there once, and
`next` says if there are more, 1,000 at most in one answer.

`columns` says which values to have of each row, and in which order.

### Views

A view keeps all of this under a name, for everybody who can open the database: `layout` (`table`, `board` or `calendar`), `group_by`,
`date_property`, filters and sorts. `search_rows` with its `view_id` gives its rows, and whatever else the request says stands in place of
what the view says. How it shows them are three things that say nothing about each other:

| Field          | What it says                                                                                                             |
| -------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `column_order` | the columns that come first; all others come after them as the database has them, also one that is made later            |
| `hidden`       | the columns that are not shown                                                                                           |
| `widths`       | `[{ "property": "Who", "width": 240 }, { "field": "title", "width": 320 }]`; any other is as wide as its kind usually is |

**What a view names and is gone** is left out, and is back when somebody restores it. A board whose `group_by` was deleted, and a calendar
without its `date_property`, are shown as a `table`, and `missing` says which of the two is gone. A change replaces what it names and keeps
everything else, also what nobody sees at the moment.

`GET …/databases/{page_id}/csv?view_id=…&today=2026-05-01` gives the rows of a view as a file for a spreadsheet, with the columns that it
shows. `today` is the day that its filters mean by that, or else the one in UTC.

### Behind a public link

A link with `"shows": "page_below_and_values"` gives whoever has it the views of each database that it shows, with its page
(`GET /api/shared/{secret}/pages/{page_id}`, in `database`), what a row has (`values`, with the page of the row), and the rows of one view:
`GET /api/shared/{secret}/pages/{page_id}/rows?view_id=…`. They go on behind a row, with its `page_id` as `after`, and in groups each group does by
itself. These answers have types of their own: no id of a person, no filter and no order that a view asks for, and nothing about what
the link does not show. [tables.md](tables.md#a-public-link) says it for people.

## With `ztl`

What is a list or an object in a request is JSON here:

```sh
ztl databases create --title "Tasks" --parent-page-id <PAGE> \
  --columns '{ "name": "Status", "kind": "select", "options": ["To do", "Done"] }' --columns '{ "name": "Due", "kind": "date" }'
ztl databases create-row <DATABASE> --title "Order seeds" --values '{ "Status": "To do" }'
ztl databases search-rows <DATABASE> --filters '{ "property": "Status", "is": "any_of", "value": ["To do"] }'
ztl properties change-page <PAGE> --values '{ "Status": "Done" }'
curl -H "Authorization: Bearer $TOKEN" "$ZETTEL/api/databases/$DATABASE/csv" > tasks.csv
```

## The assistant

The [assistant](assistant.md) of the server reads properties and asks databases as whoever asks it something. For it, and for nobody else, a person in a value is
`you` or `@Someone`, with an id that no account has. It can filter by `me`, and gets no groups by people.

## For whoever builds a screen

- **What to read:** `get_database` has the columns with their kinds and options, and the views. `search_rows` with a `view_id` has the
  rows, each with the values of the columns that the view shows. Send `today`, the day where the person is.
- **A table** shows the columns of `column_order`, then the other ones of the database, without those in `hidden`.
- **A board** is a view with `group_by`. Draw a column for each of `groups`, also for an empty one. For a card that is dragged there send
  one `move_row` with `values`, the property of the board with the `value` of the group, and with `after_page_id` or `position` for its
  place. If the view has `sorts`, the place by hand shows nothing: leave it out.
- **A calendar** asks for the days that it shows with `from` and `to`, and a `limit` of 1000.
- **Undo** is one request: `was` of the answer, as it is, to the route that gave it. `was` of `change_rows` has every row in it.
- **Saving a view:** send only the fields that the person has changed, with the `version` that you read as `expected_version`. A change of
  its place alone leaves the version as it is.
- **`in_part`** says that filters of a view name something which this person cannot see. They cannot replace the filters, and can save theirs
  as a new view.

| The socket says                      | What it means                                                         | What to do                                                                                                                                                                                                                     |
| ------------------------------------ | --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `values_changed`, `page_ids`         | these pages have other values, and other dates of their last edit     | `search_rows` as before, with these pages as `page_ids`: a row that is missing left the list, the others say with `after_page_id` or `position` and `group` where they are now, and `count` and `groups` are those of all rows |
| `pages_changed`, `pages_removed`     | pages are new, called something else, moved or gone; one can be a row | the same, or take the row away                                                                                                                                                                                                 |
| `properties_changed`, `database_ids` | a column, an option or a view of these databases is another one       | `get_database` again and its rows, if it is one of them. `null` can be any database, or a page that is no row                                                                                                                  |

A row with two people is under both, so `page_ids` gives it once for each group.

## Limits

A workspace has at most 500 properties besides the columns of its databases, a database 100 columns and 50 views, a select 500 options.
A value holds at most 100 things, a view 50 filters and 3 sorts. One request changes at most 100 rows. A question about rows reads what
its filters and sorts are about of every row of the database that you can open, so it takes longer the more there are: with 10,000 rows
some hundredths of a second.
