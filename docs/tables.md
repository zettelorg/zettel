# Tables, boards and calendars

A **database** is a page for things of one kind: tasks, books, guests, bills. Each thing is a row, and each row is a page of its own, with a
text, files and comments, if you want them. You see the same rows as a table, as a board or as a calendar.

What a program can do with it is in [databases.md](databases.md).

## Making one

- **New database** beside **New page** in the sidebar.
- **New database inside** in the menu of a page or a space in the tree.
- `/database` in the text of a page: it is made inside that page, with a link to it where you wrote.

It opens as a table with one column, **Status**. Type a name and press <kbd>Enter</kbd>, and the next one can be typed. The **+** behind the last
column adds one more: give it a name, or choose its kind alone.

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

What you paste goes over the cells from the marked one on, and into new rows below, at most 200 at once. Options that are missing are made. A cell that does
not fit, such as a word in a column of numbers, is left out, and you are told of it.

The name of a column opens its menu: another name, its options with their colours and their order, sorting, a filter, groups, its place, its width, hiding and
deleting. A column can be dragged by its name, and made wider at its edge. One that was deleted is under **+** for 30 days, with all its values.

## Views, filters and order

A **view** is a way to look at the rows, for everybody who can open the database. **+** beside the tabs adds one. Under **View** you choose its columns, its
groups, or another layout, and **Download as CSV** gives its rows to a spreadsheet.

**What you filter and sort is for you alone** until you press **Save for everybody**, or save it as a view of its own. So you can look for something without
changing what others see, also if you can only read. If somebody has changed the view meanwhile, theirs stays and you are told.

A new row gets what the filters leave no choice about: among the rows that are "To do", it is one.

## The board

Each option, person or tick is a column, and each row is a card. Drag it to another column or to another place, or press <kbd>Space</kbd> on it, carry it with
the arrows, and press <kbd>Space</kbd> again. <kbd>Esc</kbd> puts it back. A card with two people is in two columns: when it goes from one of them to a third
person, the other one keeps it.

## The calendar

Each row is on the days of its date, in a month or in a week. Drag it to another day, or carry it there with <kbd>Space</kbd> and the arrows: one that takes three
days still takes three. **+** on a day makes a row there. The week begins as it does where your browser says you are. On a phone the days with something on them are
one below the other.

## With other people

What others change appears by itself. **The row that you are in stays where it is**, also if its new value sends it elsewhere or the filter would hide it: it goes to
its place when you leave it.

If two people write in one cell, the later one is told: "somebody else put “12” there. Yours is “11”", with **Use mine** and **Keep theirs**. Several people or
options that two of you add to one cell are all there. A value that could not be saved stays above the table until you have decided what becomes of it, also after a
reload.

Undo takes back your own changes only, and none that somebody has written over since.

## Who sees what

- Whoever can **read** the database sees its rows, as far as each row is open to them, and can change nothing.
- **A public link** shows the text of a database and, if it shows the pages inside too, its rows as a list of pages. It shows no columns and no values.
- **Version history** has the text of the database, below its rows. Each row has a history of its own.
- **Export** in the menu of the page gives you the database with its rows and values: see [export.md](export.md). **Download as CSV** is for a spreadsheet.

## On a phone

The table scrolls sideways with the names in place, the board goes column by column, and a press on a name opens the row as a page.
