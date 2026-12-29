import { shownLink } from "../../../schema/shownLink";
import type { Portals } from "../../blocks/portals";
import type { LinkShowing } from "../../blocks/textBlockView";
import { focusCode } from "../../code/caret";
import { Later } from "../../Later";
import type { LazyShown } from "../lazy";
import type { LinkShows } from "./links";

export const NO_LINK_SHOWN = "What shows this link could not be loaded";

/**
 * How a line that is one link is shown as something else. What draws that is a file of its own,
 * fetched when a page first has such a line: until it has come, and if it does not come, the line is
 * there as the link that it is.
 */
export const linkShowing = (portals: Portals, shown: LazyShown, links: LinkShows): LinkShowing => ({
  portals,
  part: (editor, isOpen) => (part) => {
    const link = shownLink(part.node);
    // Drawn only for such a line. One that has just become another is gone with the next change.
    if (link === null) return null;
    const onLine = () => focusCode(editor, part.getPos);
    return (
      <Later lazy={shown} lost={NO_LINK_SHOWN}>
        {({ ShownLink }) => (
          <ShownLink
            {...part}
            {...link}
            editor={editor}
            isOpen={isOpen}
            links={links}
            onLine={onLine}
          />
        )}
      </Later>
    );
  },
});
