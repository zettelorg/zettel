import type { Editor } from "@tiptap/core";
import type { EditorState } from "@tiptap/pm/state";

import { IconButton, Tooltip } from "@/ui";

import { isTextBlock } from "../../../flat/model";
import { turnInto } from "../../../flat/turnInto";
import { type LinkShow, linkShowOf } from "../../../schema/kinds";
import { onlyLink } from "../../../schema/shownLink";
import { runAsStep } from "../../steps";
import { useEditorValue } from "../../useEditorValue";
import type { LinkShows } from "./links";
import { otherShows, SHOW_AS, SHOW_ICONS, wantPreview } from "./turn";
import { useFollowed } from "./useLinkNews";

/**
 * The line with the caret when it is one link to another site and nothing else: what it is shown
 * as now, and its address behind a space. A text, so that it is the same for the same line.
 */
function lineWithCaret({ selection }: EditorState): string | null {
  const { $from } = selection;
  // A line of the page, and not one in a table: only a block of the page has a kind.
  if ($from.depth !== 1 || !isTextBlock($from.parent)) return null;
  const href = onlyLink($from.parent);
  return href === null ? null : `${linkShowOf($from.parent.attrs["kind"]) ?? ""} ${href}`;
}

interface OffersProps {
  editor: Editor;
  links: LinkShows;
  href: string;
  shows: readonly LinkShow[];
}

/**
 * The buttons themselves. While they are there the page knows what the server has stored of its
 * links, so that a press asks about a link only if nobody has asked before.
 */
function Offered({ editor, links, href, shows }: OffersProps) {
  useFollowed(links.previews);
  const showAs = (show: LinkShow) => {
    if (runAsStep(editor, "turnInto", turnInto({ kind: show }))) wantPreview(links, href);
  };
  return shows.map((show) => (
    <Tooltip key={show} content={SHOW_AS[show]} side="bottom">
      <IconButton
        icon={SHOW_ICONS[show]}
        label={SHOW_AS[show]}
        size="sm"
        onClick={() => showAs(show)}
      />
    </Tooltip>
  ));
}

/**
 * What a link that is alone on its line can be shown as, beside the line that it is: a button for
 * each, under the link with the caret. The kind of the block changes and nothing else, and the
 * server is asked what the link leads to: the press is what asks.
 */
export function ShowLinkAs({ editor, links }: { editor: Editor; links: LinkShows }) {
  const line = useEditorValue(editor, lineWithCaret);
  const offers = useFollowed(links.offers);
  if (line === null || offers.is !== "here") return null;
  const at = line.indexOf(" ");
  const href = line.slice(at + 1);
  const shows = otherShows(offers.value, href, linkShowOf(line.slice(0, at)));
  if (shows.length === 0) return null;
  return <Offered editor={editor} links={links} href={href} shows={shows} />;
}
