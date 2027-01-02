import type { LucideIcon } from "lucide-react";

import type {
  Block,
  FileDisposition,
  FileId,
  FileKind,
  Icon,
  Inline,
  Mark,
  PageId,
  PublicBlock,
  PublicInline,
  PublicMark,
  PublicTableCell,
  TableCell,
  UserId,
} from "@/api/types";

/**
 * A block to read: as a member of the workspace gets it, or as a visitor of a public link does.
 * The two are drawn by the same code, which branches on every kind of either, so that a new kind
 * of block, of a piece of a line or of a mark stops the build until it is drawn for both.
 */
export type ReadBlock = Pick<Block, "indent" | "content"> | PublicBlock;
export type ReadContent = ReadBlock["content"];
export type ReadInline = Inline | PublicInline;
export type ReadMark = Mark | PublicMark;
export type ReadCell = TableCell | PublicTableCell;

/**
 * How a link to another site is drawn for a reader. `plain`: a link like any other, for somebody
 * who reads what the people of their own workspace wrote. `marked`: with a sign that it leaves
 * and where to, for a visitor, who reads what a stranger wrote under the address of this site.
 * `refused`: as its words, because the address should never have come.
 */
export type Leaving = "plain" | "marked" | "refused";

/** What stands for one page as it is read, by which the player that its reader has asked for is found (`players.ts`). */
export type Playing = object;

/** A page as the reader may see it. */
export interface LinkedPage {
  /** Empty for a page without a title. */
  title: string;
  icon: Icon | null;
  /** What it is drawn with if it has no icon of its own. Left out, a sheet of paper. */
  sign?: LucideIcon;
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
  /**
   * The same for a visitor, who gets names without accounts: by the place of the name in the list
   * that came with the page.
   */
  mentioned: (place: number) => string | null;
  /** Where a file of the page is fetched, or `null` if this reader cannot have it. */
  file: (id: FileId, disposition: FileDisposition) => string | null;
  /** What such a file is, as far as it is known here: a film and a sound are played. */
  kind: (id: FileId) => FileKind | null;
  /** How a link to this address, which is one of the web, is drawn. */
  leaving: (href: string) => Leaving;
  /**
   * The page that the blocks are on, where a link can be given as the player of another site: that is a page of a public
   * link. Anywhere else such a link is a link.
   */
  playing?: Playing;
}

/** For blocks that are drawn where nothing is known of pages, people and files. */
export const noSources: BlockSources = {
  page: () => null,
  person: () => null,
  mentioned: () => null,
  file: () => null,
  kind: () => null,
  leaving: () => "plain",
};
