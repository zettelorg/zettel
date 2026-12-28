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
export type Try = { is: "asking" } | { is: "refused"; words: string };

/**
 * A value that is followed. The first to follow has the server asked, and `get` gives the same
 * object until the value is another one.
 */
export interface Followed<Value> {
  subscribe: (listener: () => void) => () => void;
  get: () => Value;
}

/**
 * What the app knows of where the links of a page lead. The blocks that show a link follow it, and
 * a page without such a block never asks the server for it. Nothing here is in the document.
 */
export interface LinkShows {
  offers: Followed<Asked<Offers>>;
  /** What the server found behind each link that it was asked about, by the link. */
  previews: Followed<Asked<ReadonlyMap<string, LinkPreview>>>;
  /** The tries of whoever has this page open here, by the link. One that the server took is none. */
  tries: Followed<ReadonlyMap<string, Try>>;
  /** Asks once more for what could not be loaded. */
  again: () => void;
  /**
   * Has the server fetch what the link leads to, for the first time or once more, because a person
   * asked for that now. What comes of it is in `tries` and then in `previews`.
   */
  ask: (href: string) => void;
  /** Where the picture of a preview is: a file on this server, never the other site. */
  picture: (file: FileId) => string;
}
