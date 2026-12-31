import type { Icon, PageId } from "@/api/types";

import type { PeopleDirectory } from "../people/directory";

/** A page as the person who reads may see it. */
export interface PageEntry {
  id: PageId;
  /** Empty for a page without a title. */
  title: string;
  icon: Icon | null;
  /** It has rows, and the sign of a table where it has no icon of its own. */
  isDatabase?: boolean;
  /** Where it is, in words: "Engineering / Architecture". */
  place: string;
}

/**
 * The pages of the workspace, as the text of a page needs them. The text stores ids only: a title
 * depends on who reads, and follows the tree. Whoever shows a page gives the editor this; a document
 * without it shows "Page" for every link and offers none.
 */
export interface PageDirectory {
  /** The page, or `null` for one this person cannot read, or that is gone. */
  find: (id: PageId) => PageEntry | null;
  /** Calls back when a title, an icon, or what can be read has changed. */
  subscribe: (listener: () => void) => () => void;
  /** The pages that the words find, the best first. Without words, the ones used last. */
  search: (query: string) => readonly PageEntry[];
  /** The address of a page in this app. */
  href: (id: PageId) => string;
  open: (id: PageId) => void;
  /** Makes a page below the one that is open. */
  createSubpage: () => Promise<PageId>;
  /** Makes a database there. Without it none is offered. */
  createDatabase?: () => Promise<PageId>;
  /** The people who can be mentioned beside the pages. Without them nobody is offered. */
  people?: PeopleDirectory;
}

export const UNTITLED = "Untitled";
/** What stands for a page that this person may not read. Its title would tell them of it. */
export const UNREADABLE = "Page";

export const shownTitle = (entry: PageEntry | null): string =>
  entry === null ? UNREADABLE : entry.title || UNTITLED;
