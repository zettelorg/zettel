import { ExternalLink, Link2, type LucideIcon, Pencil } from "lucide-react";
import { type ReactNode, useEffect, useRef } from "react";

import { MenuItem } from "@/ui";

import type { LinkShow } from "../../../schema/kinds";
import { follow } from "../../format/range";
import { useCanEdit } from "../../useCanEdit";
import { backToText, Head, showAsCode } from "../ShownHead";
import type { ShownLinkProps } from "./ShownLink";
import { otherShows, SHOW_AS, SHOW_ICONS, wantPreview } from "./turn";
import { useFollowed } from "./useLinkNews";

interface LinkHeadProps {
  part: ShownLinkProps;
  icon: LucideIcon;
  /** What kind of block it is, in words of ours: what stands below are those of another site. */
  label: string;
  status?: string;
  /** The entries of the menu that only this kind has. */
  children?: ReactNode;
}

/**
 * What stands above a link that is shown as something else: what it is, and a menu with what every
 * such block can do. The kind is one attribute of the block, so that turning it into another never
 * touches the link, and two people who do so at once leave one block.
 */
export function LinkHead({ part, icon, label, status = "", children }: LinkHeadProps) {
  const { editor, href, show, links, onLine, setAttribute } = part;
  const mayEdit = useCanEdit(editor);
  const offers = useFollowed(links.offers);
  const others = mayEdit && offers.is === "here" ? otherShows(offers.value, href, show) : [];
  // The head goes with the kind, and its menu with it: the keyboard goes to the text, with the block chosen.
  const showAs = (other: LinkShow) => {
    showAsCode({ editor, onCode: () => backToText(part) }, () => {
      setAttribute("turnInto", "kind", other);
      wantPreview(links, href);
    });
  };
  const toLine = (change: () => void) => showAsCode({ editor, onCode: onLine }, change);
  return (
    <Head icon={icon} label={label} status={status}>
      <MenuItem icon={ExternalLink} onClick={() => follow(href)}>
        Open link
      </MenuItem>
      {mayEdit && (
        <MenuItem icon={Pencil} onClick={() => toLine(() => undefined)}>
          Edit link
        </MenuItem>
      )}
      {children}
      {others.map((other) => (
        <MenuItem key={other} icon={SHOW_ICONS[other]} onClick={() => showAs(other)}>
          {SHOW_AS[other]}
        </MenuItem>
      ))}
      {mayEdit && (
        <MenuItem
          icon={Link2}
          onClick={() => toLine(() => setAttribute("turnInto", "kind", "paragraph"))}
        >
          Show as link
        </MenuItem>
      )}
    </Head>
  );
}

interface DrawnProps {
  part: ShownLinkProps;
  /** What it shows now, for the styles and for whoever looks at the page with a program. */
  state: string;
  children: ReactNode;
}

/**
 * What is drawn of a link in place of its line. Escape in one of its buttons, or on its card,
 * gives the keyboard back to the text with the block chosen: the Tab key leads on from there
 * through what the block has, and never back into the text. A frame of another site keeps its
 * keys to itself, and is left by the Tab key.
 */
export function Drawn({ part, state, children }: DrawnProps) {
  const drawn = useRef<HTMLDivElement>(null);
  const { editor, getPos } = part;
  useEffect(() => {
    const element = drawn.current;
    if (element === null) return undefined;
    // Heard here only from what stands in the block: its menu is drawn elsewhere, and closes itself.
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.stopPropagation();
      backToText({ editor, getPos });
    };
    element.addEventListener("keydown", onKey);
    return () => element.removeEventListener("keydown", onKey);
  }, [editor, getPos]);
  return (
    <div ref={drawn} className="blk-link-drawn" data-state={state}>
      {children}
    </div>
  );
}

/**
 * For a link that is not shown as anything here: the line itself is the link, and this says below
 * it why. It draws nothing of the link.
 */
export function AsLine({ children }: { children: string }) {
  return <p className="blk-link-why">{children}</p>;
}
