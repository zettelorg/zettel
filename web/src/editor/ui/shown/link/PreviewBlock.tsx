import { PanelTop, RotateCw } from "lucide-react";
import type { ReactNode } from "react";

import { MenuItem } from "@/ui";
import { LinkCard } from "@/ui/LinkCard";
import { Note } from "@/ui/shown/Note";

import { useCanEdit } from "../../useCanEdit";
import { AsLine, Drawn, LinkHead } from "./LinkHead";
import type { ShownLinkProps } from "./ShownLink";
import { type PreviewState, previewState } from "./states";
import { useLinkNews } from "./useLinkNews";

export const PREVIEWS_OFF = "Link previews are turned off on this server.";

/** What the head says beside the kind, for as long as it holds. */
export const STATUS: Record<PreviewState["is"], string> = {
  off: "",
  loading: "Loading",
  unreachable: "",
  none: "",
  asking: "Asking the server",
  refused: "",
  waiting: "Fetching what the link leads to",
  ready: "",
  failed: "",
};

export const SAID = {
  unreachable: "What the server knows of this link could not be loaded.",
  none: "Nothing has been fetched of what this link leads to.",
  failed: "What this link leads to could not be fetched.",
  again: "It could not be fetched again. This is what was found before.",
} as const;

interface Asks {
  words: string;
  action: string;
  onAction: () => void;
}

/** What is said below the card, with what can be done about it. Fetching is for whoever may write. */
function asksOf(state: PreviewState, { links, href }: ShownLinkProps): Asks | null {
  const ask = () => links.ask(href);
  switch (state.is) {
    case "unreachable":
      return { words: SAID.unreachable, action: "Try again", onAction: links.again };
    case "none":
      return { words: SAID.none, action: "Fetch preview", onAction: ask };
    case "refused":
      return { words: state.words, action: "Try again", onAction: ask };
    case "failed":
      return {
        words: state.found === null ? SAID.failed : SAID.again,
        action: "Try again",
        onAction: ask,
      };
    case "off":
    case "loading":
    case "asking":
    case "waiting":
    case "ready":
      return null;
  }
}

function Says({ asks, mayAct }: { asks: Asks | null; mayAct: boolean }): ReactNode {
  if (asks === null) return null;
  if (!mayAct) {
    return (
      <p role="status" className="blk-shown-note">
        {asks.words}
      </p>
    );
  }
  return (
    <Note action={asks.action} onAction={asks.onAction}>
      {asks.words}
    </Note>
  );
}

/**
 * A link with what the server found behind it: what the other site calls the page, what it says
 * about it, and a picture, which is a file on this server. Nothing is loaded from the other site,
 * here or by anybody who reads the page. Whatever the server knows or does not know, the card is
 * the link, and opens it.
 */
export function PreviewBlock(part: ShownLinkProps) {
  const { href, links, editor } = part;
  const state = previewState(useLinkNews(links), href);
  const mayEdit = useCanEdit(editor);
  if (state.is === "off") return <AsLine>{PREVIEWS_OFF}</AsLine>;
  const found = "found" in state ? state.found : null;
  const picture = found?.picture ?? null;
  const asks = asksOf(state, part);
  // What the server could not load can be asked for again by anybody. The rest is a change.
  const mayAct = state.is === "unreachable" || mayEdit;
  return (
    <Drawn part={part} state={state.is}>
      <LinkHead part={part} icon={PanelTop} label="Link preview" status={STATUS[state.is]}>
        {mayEdit && (
          <MenuItem icon={RotateCw} onClick={() => links.ask(href)}>
            Fetch again
          </MenuItem>
        )}
      </LinkHead>
      <div className="blk-link-card">
        <LinkCard
          href={href}
          title={found?.title ?? null}
          description={found?.description ?? null}
          host={found?.host ?? null}
          picture={picture === null ? null : links.picture(picture)}
        />
      </div>
      <Says asks={asks} mayAct={mayAct} />
    </Drawn>
  );
}
