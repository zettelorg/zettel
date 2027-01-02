import { addressOf } from "./address";
import { linked } from "./inline";
import { later, useLater } from "./later";
import type { BlockSources, ReadContent } from "./sources";

interface LinkLeafProps {
  href: string;
  sources: BlockSources;
}

/** A link on a line of its own, as its address: a link for a reader who may follow it. */
function LinkLeaf({ href, sources }: LinkLeafProps) {
  return <div className="rb-text">{linked(href, href, sources)}</div>;
}

/** A link with what the server found behind it, which only a visitor of a public link is given. */
export type Card = Extract<ReadContent, { type: "link_preview"; shown: unknown }>;

interface PreviewLeafProps {
  content: Card;
  sources: BlockSources;
}

const card = later(() => import("@/ui/LinkCard"));
/** As high as a card with a picture is at least (`link-card.css`), so that little moves when it comes. */
const PICTURE_HEIGHT = "6.5rem";

/**
 * The card of a link, for a visitor: what the server found came with the page, and the picture is a file of
 * this server. It is a card only for an address of another site that this reader is to get. Anything else is
 * the link, or its words, and so is a card whose code is still on its way.
 */
export function PreviewLeaf({ content, sources }: PreviewLeafProps) {
  const here = useLater(card);
  const { href, shown } = content;
  const address = addressOf(href, sources);
  if (!address?.isOutside) return <LinkLeaf href={href} sources={sources} />;
  if (here === null) {
    return (
      <div style={shown.picture === null ? undefined : { minBlockSize: PICTURE_HEIGHT }}>
        <LinkLeaf href={href} sources={sources} />
      </div>
    );
  }
  return (
    <here.LinkCard
      href={address.href}
      title={shown.title}
      description={shown.description}
      host={shown.host}
      picture={shown.picture === null ? null : sources.file(shown.picture, "inline")}
      rel="noopener noreferrer nofollow"
    />
  );
}
