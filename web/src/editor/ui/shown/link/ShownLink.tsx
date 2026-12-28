import type { Editor } from "@tiptap/core";

import type { LinkShow } from "../../../schema/kinds";
import type { ShownLink as Link } from "../../../schema/shownLink";
import type { BlockPartProps } from "../../blocks/portals";
import type { Store } from "../../store";
import { EmbedBlock } from "../embed/EmbedBlock";
import type { LinkShows } from "./links";
import { PreviewBlock } from "./PreviewBlock";

import "../shown.css";
import "./link.css";

/** What a line that is one link is given that shows the link as something else. */
export interface ShownLinkProps extends BlockPartProps, Link {
  editor: Editor;
  /** Whether the line itself is to be seen, for this person. */
  isOpen: Store<boolean>;
  links: LinkShows;
  /** Gives the keyboard to the line that holds the link. */
  onLine: () => void;
}

const SHOWS = { link_preview: PreviewBlock, embed: EmbedBlock } satisfies Record<LinkShow, unknown>;

export function ShownLink(part: ShownLinkProps) {
  const Show = SHOWS[part.show];
  return <Show {...part} />;
}
