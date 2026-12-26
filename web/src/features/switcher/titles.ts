import type { Favorite, PageId, PageNode, RecentPage } from "@/api/types";
import { UNTITLED, type Tree } from "@/features/tree";
import type { IndexState, Titled, TitleSearch } from "@/lib/title-index";

/** The page a page is in, if the reader can open that one too. */
const aboveOf = ({ placement }: PageNode) =>
  placement.at === "child" ? placement.parent_id : null;

/** What the index of titles is told about a page. One without a title is found as "Untitled". */
export const titled = (page: PageNode): Titled<PageId> => ({
  id: page.id,
  title: page.title === "" ? UNTITLED : page.title,
  updated_at: page.updated_at,
  above: aboveOf(page),
  names: page.other_names,
});

/** Whether the index knows the same about two states of a page. Most changes are of neither. */
const sameToIndex = (old: PageNode | undefined, page: PageNode) =>
  old === page ||
  (old?.title === page.title &&
    old.updated_at === page.updated_at &&
    aboveOf(old) === aboveOf(page) &&
    old.other_names.join("\n") === page.other_names.join("\n"));

/** What changed between two trees that the index of titles has to know. */
export function titleChanges(before: Tree, after: Tree) {
  const changed: PageNode[] = [];
  for (const page of after.byId.values()) {
    if (!sameToIndex(before.byId.get(page.id), page)) changed.push(page);
  }
  const removed: PageId[] = [];
  for (const id of before.byId.keys()) if (!after.byId.has(id)) removed.push(id);
  return { changed, removed };
}

const notStarted: IndexState<PageId> = { status: "loading", answer: null, titles: 0 };

/**
 * The titles of the workspace on screen, kept in step with its tree. It exists from the first
 * drawing, and loads nothing until `start`: the worker, the compiled matcher and the index all
 * come after the first paint.
 *
 * A worker that breaks, or does not start, is replaced once, and gets the titles and the last
 * question again: after a failure the matcher's memory cannot be used, but a new worker has its
 * own. If that one fails too, titles cannot be searched until the page is loaded anew.
 */
export class Titles {
  readonly #open: () => TitleSearch<PageId>;
  readonly #listeners = new Set<() => void>();
  #search: TitleSearch<PageId> | null = null;
  /** Ends the worker that is running, and listening to it. */
  #end: (() => void) | null = null;
  /** A second worker was started already. */
  #replaced = false;
  #tree: Tree | null = null;
  /** The tree whose titles the index has. */
  #sent: Tree | null = null;
  #recent: readonly RecentPage[] = [];
  #favourites: readonly Favorite[] = [];
  #asked = "";

  constructor(open: () => TitleSearch<PageId>) {
    this.#open = open;
  }

  /** Opens the index and fills it. Call the result to end it. */
  start = (): (() => void) => {
    this.#begin();
    this.#changed();
    return () => {
      this.#end?.();
      this.#end = null;
      this.#search = null;
      this.#changed();
    };
  };

  /** Starts a worker and gives it everything there is to know. */
  #begin(): void {
    const search = this.#open();
    const stop = search.subscribe(this.#heard);
    this.#search = search;
    this.#sent = null;
    this.#end = () => {
      stop();
      search.close();
    };
    if (this.#replaceIfBroken()) return;
    this.#sendPersonal();
    this.#sendTree();
    search.ask(this.#asked);
  }

  /** Whether the worker was broken, and another one took its place. */
  #replaceIfBroken(): boolean {
    if (this.#search?.state().status !== "unavailable" || this.#replaced) return false;
    this.#replaced = true;
    this.#end?.();
    this.#begin();
    return true;
  }

  readonly #heard = (): void => {
    this.#replaceIfBroken();
    this.#changed();
  };

  readonly #changed = (): void => {
    for (const listener of this.#listeners) listener();
  };

  subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  state = (): IndexState<PageId> => this.#search?.state() ?? notStarted;

  /** The tree as it is now. Only what changed since the last one is sent on. */
  setTree(tree: Tree): void {
    this.#tree = tree;
    this.#sendTree();
  }

  #sendTree(): void {
    const [search, tree, sent] = [this.#search, this.#tree, this.#sent];
    if (search === null || tree === null || tree === sent) return;
    this.#sent = tree;
    if (sent === null) {
      search.load([...tree.byId.values()], titled);
      return;
    }
    const { changed, removed } = titleChanges(sent, tree);
    // After a change of access the tree is read anew, and may be another one altogether.
    if (changed.length + removed.length > tree.byId.size / 2) {
      search.load([...tree.byId.values()], titled);
    } else {
      search.patch(changed.map(titled), removed);
    }
  }

  /** What the person opened and marked: among equal matches those come first. */
  setPersonal(recent: readonly RecentPage[], favourites: readonly Favorite[]): void {
    if (recent === this.#recent && favourites === this.#favourites) return;
    this.#recent = recent;
    this.#favourites = favourites;
    this.#sendPersonal();
  }

  #sendPersonal(): void {
    this.#search?.personal(
      this.#recent,
      this.#favourites.map(({ page_id }) => page_id),
    );
  }

  ask(text: string): void {
    this.#asked = text;
    this.#search?.ask(text);
  }
}
