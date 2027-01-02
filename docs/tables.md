# Tables, boards and calendars

A **database** is a page for things of one kind: tasks, books, guests, bills. Each thing is a row, and each row is a page of its own, with a
text, files and comments, if you want them. You see the same rows as a table, as a board or as a calendar.

What a program can do with it is in [databases.md](databases.md).

## Making one

- **New database** beside **New page** in the sidebar.
- **New database inside** in the menu of a page or a space in the tree.
- `/database` in the text of a page, and **New database**: it is made inside that page, and its rows stand where you wrote.

It opens as a table with one column, **Status**. Type a name and press <kbd>Enter</kbd>, and the next one can be typed. The **+** behind the last
column adds one more: give it a name, or choose its kind alone. In a wide table it is quicker under **View** > **Columns** > **Add a column…**. **The kind of a
column is chosen once**: to have another one, add a column of that kind and copy the values into it.

**A page that is there already** becomes a database with **Turn into a database…** in the menu at its top, for whoever has full access to it. The pages right
inside it are its rows from then on, with everything in them, and no longer stand in the sidebar. You are told first how many they are. Its text stays, below the table.
**This cannot be undone**: a database does not turn back into a page, you can only move its rows out again. If you want to keep the page as it is, make a database inside
it or beside it, and drag the pages that are to be its rows into it in the tree.

| Kind                 | For                                                                               |
| -------------------- | --------------------------------------------------------------------------------- |
| Text, Number, URL    | what you write                                                                    |
| Select, Multi-select | one option, or several. An option that is not there yet is made while you type it |
| Date                 | a day, or several in a row                                                        |
| Checkbox             | yes or no                                                                         |
| Person               | people of the workspace                                                           |
| Relation             | other pages: any of them, or the rows of one database                             |

## Properties of any page

Such values are not only for rows. **Add a property** under the title of a page gives it one, and other pages can have the same. On a row, it adds a
column to its database.

## The table

A press on a cell writes in it, and a press on a checkbox ticks it. The button at the end of a name opens the row beside the table, and **Open as page**
there opens it whole.

| Key                                                         | What it does                                            |
| ----------------------------------------------------------- | ------------------------------------------------------- |
| arrows, <kbd>Home</kbd>, <kbd>End</kbd>, <kbd>Page Up</kbd> | go from cell to cell, up to the names of the columns    |
| a letter or a digit                                         | writes over the cell                                    |
| <kbd>Enter</kbd>                                            | writes in the cell, and stores it and goes down         |
| <kbd>Tab</kbd>                                              | stores it and goes right; behind the last cell, on      |
| <kbd>Shift</kbd> <kbd>Enter</kbd>                           | a new line in a text                                    |
| <kbd>Esc</kbd>                                              | gives up what was typed                                 |
| <kbd>Shift</kbd> with an arrow or a press                   | marks several cells                                     |
| <kbd>Delete</kbd>                                           | empties what is marked. A row keeps its name            |
| <kbd>Ctrl</kbd> <kbd>C</kbd>, <kbd>X</kbd>, <kbd>V</kbd>    | copies, cuts and pastes, also from and to a spreadsheet |
| <kbd>Ctrl</kbd> <kbd>Z</kbd>, with <kbd>Shift</kbd>         | takes back what you did last, and does it again         |
| <kbd>Ctrl</kbd> <kbd>Enter</kbd>                            | opens the row                                           |
| <kbd>Shift</kbd> <kbd>F10</kbd>                             | opens the menu of the row                               |
| <kbd>Alt</kbd> <kbd>↑</kbd> <kbd>↓</kbd>                    | moves the row, where nothing sorts the rows             |

On a Mac it is <kbd>⌘</kbd> in the place of <kbd>Ctrl</kbd>.

What you paste goes over the cells from the marked one on, and into new rows below. At most 200 rows are made at once, and then you are asked whether to paste the
next ones. Options that are missing are made. A cell that does not fit is left out, and you are told why: a word in a column of numbers, a text of more than 2,000
characters, an empty name over the name of a row. One <kbd>Ctrl</kbd> <kbd>Z</kbd> takes back all of it. A name with a comma stands in quotes among others:
`"Smith, Ann", Ben`.

**…** at the end of a name has what can be done with the row: open it, move it, or put it in the trash, and with several rows marked, all of them go to the trash. The
toast about that has **Undo**. The same menu is on a row that is open beside the table.

**To put a row in another place**, drag it by its name: a line shows where it would go, and near the upper or the lower edge the table scrolls.
<kbd>Alt</kbd> <kbd>↑</kbd> <kbd>↓</kbd> does the same, and so does the menu, with **Move up**, **Move down**, **Move to the top** and **Move to the bottom**. That
is the way on a phone. If several rows are marked and you drag one of them, all of them go along, at most 100 at once. In a view with groups, and with the menu,
one row goes at a time. <kbd>Ctrl</kbd> <kbd>Z</kbd> puts them back.

- **Where the view has groups**, a row that is dragged into another one gets its value, as a card does on the board. **Move to group** in the menu does it too.
- **Where something sorts the rows**, a row cannot be put between two others. You are told by what they are sorted, and **Remove the sorting** shows you, and you
  alone, the order that people gave the rows. Into another group a row can go all the same.

The name of a column opens its menu: another name, its options with their colours and their order, sorting, a filter, groups, its place, its width, hiding and
deleting. A column can be dragged by its name, and made wider at its edge. One that was deleted is under **+** for 30 days, with all its values. An option that was
deleted can be brought back for as long, where the options are changed, on every row that had it.

## Views, filters and order

A **view** is a way to look at the rows, for everybody who can open the database. **+** beside the tabs adds one. Under **View** you choose its columns, its
groups, or another layout: that is for everybody. **Download as CSV** gives its rows to a spreadsheet, as the view is saved. Your own filters are not in the file.

**What you filter and sort is for you alone** until you press **Save for everybody**, or save it as a view of its own. So you can look for something without
changing what others see, also if you can only read. It stays while you look at another view, until you leave the page. If somebody has changed the view meanwhile,
theirs stays and you are told.

A new row gets what the filters leave no choice about: among the rows that are "To do", it is one.

## The board

Each option, person or tick is a column, and each row is a card. Drag it to another column or to another place, or press <kbd>Space</kbd> on it, carry it with
the arrows, and press <kbd>Space</kbd> again. <kbd>Esc</kbd> puts it back. A card with two people is in two columns: when it goes from one of them to a third
person, the other one keeps it.

## The calendar

Each row is on the days of its date, in a month or in a week. Drag it to another day, or carry it there with <kbd>Space</kbd> and the arrows: one that takes three
days still takes three. **+** on a day makes a row there. A line above the days says how many rows have no date, and lists them. The week begins as it does where your browser says you are. On a phone the days are small, with a dot where
something is, and what is on them stands below. Press a day to add something there.

## In the text of a page

The rows of a database can stand in the text of any page, among its lines. Write `/database` there:

- **New database** makes one inside of the page.
- **Existing database** shows one that there is, which you choose by its name. It stays where it is in the sidebar.

It is the same table, board or calendar as on its own page, and is changed in the same way. A table has its first rows there, and **Open all** leads to the
others. Each place has a view of its own: show the same database twice, once as a table and once as a board. The view that you choose is for you. **… > Show “Board” here
to everybody** has the page show it to all who read it.

With the keyboard, go to the block with the arrows, press <kbd>Enter</kbd> to go into the rows, and <kbd>Esc</kbd> to come back to the text. <kbd>Ctrl</kbd> <kbd>Z</kbd>
in the rows takes back what you did in the rows, and in the text what you wrote.

The page holds no row and no name of it. So everybody sees what they can open: somebody who cannot open the database reads that there is one, and not what it is called. If the database
is in the trash, that is said there. On a public page, in an older version and in an export it is a link, and so it is in the text of the database itself.

In Markdown it is a link to the database, alone in its paragraph, with `database` behind the address: `[Tasks](zettel:page/… "database")`. The id of a view can follow that
word.

## With other people

What others change appears by itself. **The row that you are in stays where it is**, also if its new value sends it elsewhere or the filter would hide it: it goes to
its place when you leave it.

If two people write in one cell, the later one is told: "somebody else put “12” there. Yours is “11”", with **Use mine** and **Keep theirs**. Several people or
options that two of you add to one cell are all there. Of many cells that you paste, only the one that somebody else has changed waits for you.

**A value that you have typed is saved, or on its way, or shown to you.** One that could not be saved stays above the table until you have decided what becomes of it, also
after a reload, and also if the tab was closed, or somebody else took the row or the column away, while you were typing. What another tab has not saved comes to you when that one is closed.

Undo takes back your own changes only, and none that somebody has written over since. Of many cells that were changed as one, it takes back all the others. If the server does not
answer, press the keys again.

## Who sees what

- Whoever can **read** the database sees its rows, as far as each row is open to them, and can change nothing.
- **A public link** shows the text of a database and, if it shows the pages inside too, its rows as a list of pages. With **Show columns and values**, which is off
  until you turn it on, it shows the saved views as well, each with its columns, its filters and its order: see [A public link](#a-public-link).
- **Version history** has the text of the database, below its rows. Each row has a history of its own.
- **Export** in the menu of the page gives you the database with its rows and values: see [export.md](export.md). **Download as CSV** is for a spreadsheet.

### A public link

**Show columns and values** is a switch in the form of a link that shows the pages below its page too. It is about every database that the link shows, and about
all of their columns: also those that a view hides, and those that you add later. Each visitor can then

- choose a view, and read its rows as a table. A board is a table with its groups, and a calendar a table;
- open a row, which has its values under its title;
- change nothing, not even a filter for themselves.

What the link does not show stays out of it, and nothing says that there is something:

- A row that is restricted is in no view, no group and no number.
- A relation has only the pages that the link shows. If it shows none of them, the row has no value there.
- People are there by name, as in the text of a page, and never with an address. Somebody who has left the workspace is “Someone”. A filter by **me** finds
  nothing: a visitor is nobody of yours.
- Tags are shown if they are a column of the database: those of each row, and no list of the others.
- A group without a row that the link shows is left out, with its name.
- An address that leads into your Zettel is left out. A visitor could not open it.

Whoever can edit a view changes what visitors see of it. A filter that names something they cannot see works as if nothing had it.

## On a phone

The table scrolls sideways with the names in place, the board goes column by column, and a press on a name opens the row as a page. **…** beside a name has its menu.
