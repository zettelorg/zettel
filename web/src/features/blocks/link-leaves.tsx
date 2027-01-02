import { addressOf } from "./address";
import { linked } from "./inline";
import { fetchedLater } from "./later";
import type { BlockSources, ReadContent } from "./sources";

/** A link with what the server found behind it, which only a visitor of a public link is given. */
export type Card = Extract<ReadContent, { type: "link_preview"; shown: unknown }>;
/** A link to a video, a map or the like, which only a visitor of a public link is given as such. */
export type Playable = Extract<ReadContent, { type: "embed"; picture: unknown }>;

export interface LinkLeafProps<Content extends Card | Playable> {
  content: Content;
  sources: BlockSources;
}

/** As high as a card with a picture is at least (`link-card.css`), so that little moves when it comes. */
const PICTURE_HEIGHT = "6.5rem";

/**
 * What a link is drawn as that is more than its address. It is a file of its own, which a text without such a block never asks
 * for. Until it is here, and if it does not come, the block is the link.
 */
const useCards = fetchedLater(() => import("./cards"));

/**
 * A link on a line of its own, as a card with what was found behind it or with the player that it leads to. It is that only for an
 * address of another site that this reader is to get. Anything else is the link, or its words.
 */
export function LinkLeaf({ content, sources }: LinkLeafProps<Card | Playable>) {
  const { href } = content;
  const isCard = addressOf(href, sources)?.isOutside === true;
  const cards = useCards(isCard);
  const line = <div className="rb-text">{linked(href, href, sources)}</div>;
  if (!isCard || cards === "none") return line;
  if (cards === "coming") {
    const hasPicture = content.type === "link_preview" && content.shown.picture !== null;
    return <div style={hasPicture ? { minBlockSize: PICTURE_HEIGHT } : undefined}>{line}</div>;
  }
  return content.type === "embed" ? (
    <cards.PlayedLeaf content={content} sources={sources} orElse={line} />
  ) : (
    <cards.PreviewLeaf content={content} sources={sources} />
  );
}
