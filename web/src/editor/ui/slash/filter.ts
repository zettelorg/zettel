/** Something a person looks for by typing a part of its name, or of another word for it. */
export interface Named {
  label: string;
  words: readonly string[];
  shortcut: string | null;
}

const fold = (text: string): string => text.trim().toLowerCase();

/** Whether the letters of `query` appear in `text` in that order: "hd2" finds "Heading 2". */
function hasInOrder(text: string, query: string): boolean {
  let at = 0;
  for (const letter of query) {
    at = text.indexOf(letter, at) + 1;
    if (at === 0) return false;
  }
  return true;
}

/** Lower is better. `null` is no match. */
const TESTS: readonly ((item: Named, query: string) => boolean)[] = [
  ({ label }, query) => fold(label).startsWith(query),
  ({ shortcut }, query) => shortcut === query,
  ({ label }, query) =>
    fold(label)
      .split(" ")
      .some((word) => word.startsWith(query)),
  ({ words }, query) => words.some((word) => word.startsWith(query)),
  ({ label }, query) => fold(label).includes(query),
  ({ label }, query) => hasInOrder(fold(label).replaceAll(" ", ""), query.replaceAll(" ", "")),
];

function rank(item: Named, query: string): number | null {
  const found = TESTS.findIndex((test) => test(item, query));
  return found === -1 ? null : found;
}

/** The items that the typed words find, the best first; all of them for no words. */
export function find<Item extends Named>(items: readonly Item[], typed: string): Item[] {
  const query = fold(typed);
  if (query === "") return [...items];
  return items
    .flatMap((item, order) => {
      const score = rank(item, query);
      return score === null ? [] : [{ item, score, order }];
    })
    .toSorted((a, b) => a.score - b.score || a.order - b.order)
    .map(({ item }) => item);
}
