import type { FileDisposition, FileId, Icon, PageId, UserId } from "@/api/types";

/** A page as the reader may see it. */
export interface LinkedPage {
  /** Empty for a page without a title. */
  title: string;
  icon: Icon | null;
  /** Its address in this app. */
  href: string;
}

/**
 * What the blocks of a page do not say themselves, because it depends on who reads: they hold ids
 * only. Whoever draws blocks gives these, for the reader it draws them for. A visitor of a public
 * link gets other answers than a member of the workspace.
 */
export interface BlockSources {
  /** The page, or `null` for one this reader may not open, or that is gone. Its title would tell of it. */
  page: (id: PageId) => LinkedPage | null;
  /** What a person is called, or `null` if the reader may not know. */
  person: (id: UserId) => string | null;
  /** Where a file of the page is fetched, or `null` if this reader cannot have it. */
  file: (id: FileId, disposition: FileDisposition) => string | null;
}

/** For blocks that are drawn where nothing is known of pages, people and files. */
export const noSources: BlockSources = {
  page: () => null,
  person: () => null,
  file: () => null,
};
