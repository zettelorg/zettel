import { LinkCard } from "@/ui/LinkCard";

import { addressOf } from "./address";
import { linked } from "./inline";
import type { BlockSources, ReadContent } from "./sources";

interface LinkLeafProps {
  href: string;
  sources: BlockSources;
}

/** A link on a line of its own, as its address: a link for a reader who may follow it. */
export function LinkLeaf({ href, sources }: LinkLeafProps) {
  return <div className="rb-text">{linked(href, href, sources)}</div>;
}

interface PreviewLeafProps {
  content: Extract<ReadContent, { type: "link_preview" }>;
  sources: BlockSources;
}

/**
 * A link with what the server found behind it, for a reader who was given that: a visitor of a
 * public link, whose page comes with it. The picture is a file of this server. Without it, as in
 * an older version of a page, and for an address that this reader is not to get, it is the link.
 */
export function PreviewLeaf({ content, sources }: PreviewLeafProps) {
  const { href } = content;
  const found = "shown" in content ? content.shown : null;
  const address = addressOf(href, sources);
  if (found === null || !address?.isOutside) {
    return <LinkLeaf href={href} sources={sources} />;
  }
  return (
    <LinkCard
      href={address.href}
      title={found.title}
      description={found.description}
      host={found.host}
      picture={found.picture === null ? null : sources.file(found.picture, "inline")}
      rel="noopener noreferrer nofollow"
    />
  );
}
