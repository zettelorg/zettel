import type { LinkPreview, LinkPreviewContent, LinkPreviewState } from "@/api/types";

import { type Embed, embedOf } from "../embed/embedOf";
import type { Asked, Offers, Try } from "./links";

/** What is known of the links of a page at one moment, for one block to read its own state from. */
export interface LinkNews {
  offers: Asked<Offers>;
  previews: Asked<ReadonlyMap<string, LinkPreview>>;
  tries: ReadonlyMap<string, Try>;
}

/**
 * What a preview shows. `found` is what the server found the last time that it worked, which stays
 * while it looks again and after a try that failed.
 */
export type PreviewState =
  /** Whoever runs the server has turned previews off: the block is its link. */
  | { is: "off" }
  | { is: "loading" }
  /** The server did not say what it knows. */
  | { is: "unreachable" }
  /** Nobody has asked the server about this link. */
  | { is: "none" }
  | { is: "asking"; found: LinkPreviewContent | null }
  | { is: "refused"; words: string; found: LinkPreviewContent | null }
  | { is: "waiting"; found: LinkPreviewContent | null }
  | { is: "ready"; found: LinkPreviewContent }
  | { is: "failed"; found: LinkPreviewContent | null };

const STORED = {
  waiting: ({ shown }) => ({ is: "waiting", found: shown }),
  // One that is ready has something to show. Without it, nothing was found.
  ready: ({ shown }) =>
    shown === null ? { is: "failed", found: null } : { is: "ready", found: shown },
  failed: ({ shown }) => ({ is: "failed", found: shown }),
} satisfies Record<LinkPreviewState, (preview: LinkPreview) => PreviewState>;

export function previewState({ offers, previews, tries }: LinkNews, href: string): PreviewState {
  if (offers.is === "here" && offers.value.link_previews === "off") return { is: "off" };
  if (offers.is === "failed" || previews.is === "failed") return { is: "unreachable" };
  if (offers.is === "loading" || previews.is === "loading") return { is: "loading" };
  const preview = previews.value.get(href);
  const tried = triedState(tries.get(href), preview ?? null);
  if (tried !== null) return tried;
  return preview === undefined ? { is: "none" } : STORED[preview.state](preview);
}

/**
 * What a try of this reader makes of the block. A refusal is about the preview that was stored
 * when it came: once another one is there, as when somebody else has asked, it says nothing more.
 */
function triedState(tried: Try | undefined, stored: LinkPreview | null): PreviewState | null {
  const found = stored?.shown ?? null;
  if (tried === undefined) return null;
  if (tried.is === "asking") return { is: "asking", found };
  return tried.over === stored ? { is: "refused", words: tried.words, found } : null;
}

/**
 * What the server found behind the link, whatever became of it since, or `null`. Where previews
 * are turned off nobody is shown a stored one, and nothing of it either.
 */
export function foundOf(
  { offers, previews }: Pick<LinkNews, "offers" | "previews">,
  href: string,
): LinkPreviewContent | null {
  const isOn = offers.is === "here" && offers.value.link_previews === "on";
  if (!isOn || previews.is !== "here") return null;
  return previews.value.get(href)?.shown ?? null;
}

/** What an embed shows, before its reader has said anything. */
export type EmbedState =
  /** Whoever runs the server has turned embeds off: the block is its link. */
  | { is: "off" }
  /** No site that this version knows shows this link in a frame: the block is its link. */
  | { is: "unknown" }
  /** The server has not said yet whether it shows embeds, or could not be asked. */
  | { is: "loading" | "unreachable"; embed: Embed }
  /** It can be shown, once the reader asks for it. */
  | { is: "offered"; embed: Embed };

export function embedState({ offers }: Pick<LinkNews, "offers">, href: string): EmbedState {
  if (offers.is === "here" && offers.value.embeds === "off") return { is: "off" };
  const embed = embedOf(href);
  if (embed === null) return { is: "unknown" };
  if (offers.is === "here") return { is: "offered", embed };
  return { is: offers.is === "failed" ? "unreachable" : "loading", embed };
}
