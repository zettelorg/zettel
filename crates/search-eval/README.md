# Search quality

Measures whether search finds the page a person means. Everything here is invented; nothing comes from a real workspace.

| File                            | Holds                                                                                                           |
| ------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| `data/pages.toml`               | 93 hand-written pages in seven languages, with authors, ages, visits and who may read them                      |
| `data/queries.toml`             | 197 judged queries of 14 kinds. `want` is the answer, `also` may stand above it                                 |
| `data/queries-independent.toml` | 111 queries for the same pages by somebody who did not know the rules (5 on the wrong keyboard layout)          |
| `data/pages-notes.toml`         | 34 more pages, from the notes of a family and a small company, half of them German                              |
| `data/queries-notes.toml`       | 147 queries for them and for some of the others                                                                 |
| `data/topics.toml`, `words-*`   | vocabulary of the filler pages. `words-en.txt` comes from SCOWL, whose terms are in `words-en.COPYRIGHT`        |
| `src/corpus.rs`                 | `Corpus::new(seed, size).page(n)`: any page of a workspace of any size, always the same                         |
| `src/judge.rs`                  | `judge(queries, corpus, search)`: hit rates, and every hit that the person who searches may not see             |
| `src/titles.rs`                 | the title search of the browser over that workspace                                                             |
| `tests/titles.rs`               | the gate: how many of the 66 queries about titles find their page among the first three                         |
| `src/texts.rs`                  | the search of the server over that workspace. What the server asks the database is looked up in memory          |
| `tests/texts.rs`                | the gate for texts: how many of 100 queries find their page among the first 1, 3 and 10                         |
| `data/birdhouse-*`              | 957 pages of a household and a small company, 394 judged queries, and regression cases (see below)              |
| `src/birdhouse.rs`              | those pages in workspaces of any size, asked at every entrance                                                  |
| `src/switcher.rs`               | the one list that the quick switcher makes of its own titles and the pages of the server                        |
| `tests/birdhouse.rs`            | the gate for them: no kind of query does worse than `tests/birdhouse.tsv` says, in small workspaces too         |
| `data/birdhouse-meaning.json`   | 100 more queries for its first 764 pages, and 20 that no page is about: what search by meaning adds (see below) |
| `tests/meaning/`                | the gate for those, with the real model and without it: `tests/meaning.tsv` has the numbers                     |
| `tests/pasted.rs`               | whoever pastes a title finds that page first, in the browser and on the server                                  |

`cargo run --release -p zettel-search-eval --example titles -- 125000` measures a larger workspace, and the
time of every key. `--example texts -- 125000` does the same for texts, with the time to build the index, its
size and the memory it takes.

**Sets.** `tune`: the constants of `zettel-find` are fitted to these only. `check`: not used for fitting, but its
misses were read while the rules were written, so it is not independent. `fresh`: written after the rules and
constants. No rule was changed because of a miss in it. When you change a rule because of a `fresh` query, write new
ones. `independent`: report it separately and judge progress by it. No rule and no constant changes because of one of
its queries.

`notes`: written before anybody searched for them, to choose rules with, because a family writes in two languages and
the other sets hardly do. `Corpus::with_notes` puts their pages behind all others, so that no other number changes.

**Meaning** (16 queries such as "vacation" for a page called "Annual leave") is reported and never required: words
cannot solve it.

**Filler pages never answer a judged query of two or more words by their title**; otherwise an honest hit would count
as a miss. The independent queries are not protected like that, so many of their misses are filler pages that answer
just as well. For queries of one word this ambiguity stays, and in the `person` kind too, because every filler name
occurs in about one page in ten. Read those rows as comparisons between versions, not as absolute quality.

## Birdhouse

A workspace as people have them: notes of a family and of a small company in four languages, journals, meetings, a few very long
pages. `birdhouse-queries.json` was judged before anybody searched (`first` by whoever wrote the pages, `second` put as people and
AI clients put things). `birdhouse-cases.toml` has what those do not have: pieces of words, rare names, headings, pages about
something against pages that name it, places in the tree, tags. `birdhouse-messy.toml` makes a second workspace of them, as after
an import: empty pages, many with one title, copies, commands, and one enormous page with every word. `birdhouse-regressions.toml`
has what was wrong in that workspace once: common words, tags and comments of very long pages, pages of one template, two letters
to leave out, words that only begin alike, accents. These are **regression cases, and no measure**: they were written together with
what fixes them, in one commit. So none of them is held out, and they are no part of `all`.

Every query is asked at three entrances: the route, the titles of the browser, and the list of the quick switcher.
`web/src/features/switcher/judged.test.ts` compares that list with what the switcher shows.

**Two halves.** Of each kind in each set, every second query by a number made of its text is held out. Fit rules and numbers to the
others alone, and look at the marks of the held-out ones once a change is made: `--example birdhouse` shows them only with
`-- held`, and never which of them were missed. `-- misses` lists the others.

**No number of `tests/birdhouse.tsv` gets worse**, and no judgement changes. `-- floor` only raises. Where search does something
else on purpose, a query has a second judgement (`also_now`), its first one stays, and the gate takes either. There are two:

- `opening checklist` and `restart order`. Six and four pages are called just that and say the same, and one other page has the
  words in its text. The first judgement wants one of the copies above that other page. Now all of them stay above it, because
  whoever types the title of a page may want any page of that title, and in a large workspace very many pages have the words.
  That costs eight pages above the other one, which the numbers of the kind `copies` would show.

**Junk** is the number of pages above the first wanted one, among the first ten, that nobody wants. A page that lacks a word is listed rather than left out, so a query whose page no entrance can find by its words
has more junk than it had when such a list was empty: read it beside the first three columns.

## Meaning

`data/birdhouse-meaning.json` was written by somebody who knew neither the code nor the other queries: 50 of ordinary words, 15 whole
questions, 10 about something far down in a long page, 25 in other words than the page has, and 20 that no page is about.

**All of them are held out. Nothing is fitted to them**: no rule, no number, no model, no way to cut a page, and not the threshold
of the model either, which is older. Do not look at which of them are missed to make search better. If you did, write new ones.

`tests/meaning/` asks them as the server does, for the words and for the similar pages, with the model that the server has. A
page is in view if it is among the first ten or among the five similar ones. `tests/meaning.tsv` has for each kind how many that are,
by the words alone and with the similar pages. For `nonsense` it is how many found nothing that search is sure of, and then how many had
no similar page either.

**What is close counts for neither side.** The numbers of a model differ a little from processor to processor. So the last two columns are a
range: how many are in view for sure, and how many at most. A page is for neither if it is nearer to the threshold, or to the last place
that is shown, than the model can be off. How far that is was measured, and `tests/meaning/range.rs` says how. At the moment no query is that close, so both columns are the same.

**It is a ratchet.** It fails if what was sure is not even possible any more. It fails as well if more is sure than was possible, until that is written down:

```sh
ZETTEL_ACCEPT=1 mise run test:meaning
```

That never writes a lower one. Only `test:meaning` has the model for sure: `test:rust` leaves this test out if it was not fetched, and says so.
