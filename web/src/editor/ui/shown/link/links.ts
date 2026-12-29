import type { FileId, Info, LinkPreview } from "@/api/types";

import type { LinkShow } from "../../../schema/kinds";

/** Something that the server is asked for, as far as its answer has come. */
export type Asked<Answer> = { is: "loading" } | { is: "failed" } | { is: "here"; value: Answer };

/** Whether the server shows previews and embeds at all: whoever runs it can turn either off. */
export type Offers = Pick<Info, "link_previews" | "embeds">;

/** Which of them each kind of block needs. */
export const OFFER = {
  link_preview: "link_previews",
  embed: "embeds",
} as const satisfies Record<LinkShow, keyof Offers>;

/** What became of asking the server to fetch what a link leads to. */
export type Try =
  | { is: "asking" }
  /** `over`: what the server had of the link when it refused, the same object as in `previews`. */
  | { is: "refused"; words: string; over: LinkPreview | null };

/**
 * A value that is followed. The first to follow has the server asked, and `get` gives the same
 * object until the value is another one.
 */
export interface Followed<Value> {
  subscribe: (listener: () => void) => () => void;
  get: () => Value;
}

/**
 * What the server knows of where the links of a page lead, and what it does about them. Whoever
 * shows the page gives it, and keeps it the same object while the page is the same. A page without
 * a block that shows a link never asks the server for any of it.
 */
export interface LinkSource {
  offers: Followed<Asked<Offers>>;
  /** What the server found behind each link that it was asked about, by the link. */
  previews: Followed<Asked<ReadonlyMap<string, LinkPreview>>>;
  /** Asks once more for what could not be loaded. */
  again: () => void;
  /**
   * Has the server look at what the link leads to, for the first time or once more. It ends when
   * the server has taken that on, with the link in `previews`, and fails with what the server said.
   */
  find: (href: string) => Promise<void>;
  /** Where the picture of a preview is: a file on this server, never the other site. */
  picture: (file: FileId) => string;
}

/**
 * What the app knows of where the links of a page lead: that of the server, and what whoever has
 * the page open here has asked for. The blocks that show a link follow it. Nothing here is in the
 * document.
 */
export interface LinkShows extends Omit<LinkSource, "find"> {
  /** The tries of whoever has this page open here, by the link. One that the server took is none. */
  tries: Followed<ReadonlyMap<string, Try>>;
  /**
   * Has the server fetch what the link leads to, because a person asked for that now. What comes
   * of it is in `tries` and then in `previews`.
   */
  ask: (href: string) => void;
}
