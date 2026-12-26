import type { Favorite, PageId, PageNode, RecentPage } from "@/api/types";
import type { Tree } from "@/features/tree";
import type { IndexState, TitleSearch } from "@/lib/title-index";

/** What changed between two trees that the index of titles has to know. */
export function titleChanges(before: Tree, after: Tree) {
  const changed: PageNode[] = [];
  for (const page of after.byId.values()) {
    const old = before.byId.get(page.id);
    // A move changes neither, and most changes are moves.
    const same = old === page || (old?.title === page.title && old.updated_at === page.updated_at);
    if (!same) changed.push(page);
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
 */
export class Titles {
  readonly #open: () => TitleSearch<PageId>;
  readonly #listeners = new Set<() => void>();
  #search: TitleSearch<PageId> | null = null;
  #tree: Tree | null = null;
  /** The tree whose titles the index has. */
  #sent: Tree | null = null;
  #recent: readonly RecentPage[] = [];
  #favourites: readonly Favorite[] = [];

  constructor(open: () => TitleSearch<PageId>) {
    this.#open = open;
  }

  /** Opens the index and fills it. Call the result to end it. */
  start = (): (() => void) => {
    const search = this.#open();
    this.#search = search;
    const stop = search.subscribe(this.#changed);
    this.#sendPersonal();
    this.#sendTree();
    this.#changed();
    return () => {
      stop();
      search.close();
      if (this.#search !== search) return;
      this.#search = null;
      this.#sent = null;
      this.#changed();
    };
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
      search.load([...tree.byId.values()]);
      return;
    }
    const { changed, removed } = titleChanges(sent, tree);
    // After a change of access the tree is read anew, and may be another one altogether.
    if (changed.length + removed.length > tree.byId.size / 2) search.load([...tree.byId.values()]);
    else search.patch(changed, removed);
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
    this.#search?.ask(text);
  }
}
