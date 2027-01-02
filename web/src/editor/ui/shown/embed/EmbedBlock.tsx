import { EyeOff } from "lucide-react";

import { focusStill } from "@/lib/focus";
import { SITES } from "@/lib/embeds/sites";
import { MenuItem } from "@/ui";
import { addressShown } from "@/ui/LinkCard";
import { SHAPES, WHAT } from "@/ui/shown/embed/frame";
import { type Around, PlayerRoom, SIGNS } from "@/ui/shown/embed/Player";
import { Note } from "@/ui/shown/Note";

import { focusText } from "../../../focusText";
import { idOf } from "../../../flat/model";
import { AsLine, Drawn, LinkHead } from "../link/LinkHead";
import type { ShownLinkProps } from "../link/ShownLink";
import { embedState, foundOf } from "../link/states";
import { useFollowed } from "../link/useLinkNews";
import { usePlayer } from "./pressed";

export const EMBEDS_OFF = "Embeds are turned off on this server.";
export const NOT_A_KIND = "This link cannot be shown here as an embed.";
export const UNREACHABLE = "The server did not say whether it shows embeds.";

/** The text of the page has the keyboard when nothing else of it has. */
const inText = ({ editor }: ShownLinkProps): Around => ({
  text: editor.view.dom,
  giveBack: (to) => {
    if (editor.isDestroyed) return;
    if (to === editor.view.dom) focusText(editor);
    else focusStill(to);
  },
});

/**
 * A link to a video, a map or the like, with what the other site shows of it in a frame. Nothing
 * of that site is loaded until the reader of the page asks for it, each for themselves and anew
 * with every visit of the page: until then a picture stands there that this server has, and words
 * of ours that say what asking tells the other site. What it is and where it leads stands above the
 * frame, whatever the frame shows. A page shows one such frame at a time (`Players`): asking for
 * this one makes a card of the one that was shown. A block that leaves the page and comes back is a
 * card again.
 */
export function EmbedBlock(part: ShownLinkProps) {
  const { href, links, editor, node } = part;
  const offers = useFollowed(links.offers);
  const previews = useFollowed(links.previews);
  const state = embedState({ offers }, href);
  const frame = "embed" in state ? state.embed.frame : "";
  const block = idOf(node);
  const [player, setPlayer] = usePlayer(editor, block === null ? null : { block, frame });
  if (state.is === "off") return <AsLine>{EMBEDS_OFF}</AsLine>;
  if (state.is === "unknown") return <AsLine>{NOT_A_KIND}</AsLine>;
  const { kind } = state.embed;
  const shape = SHAPES[kind];
  const isOffered = state.is === "offered";
  const isShown = player === "shown" && isOffered;
  const picture = foundOf({ offers, previews }, href)?.picture ?? null;
  return (
    <Drawn part={part} state={isShown ? "shown" : state.is}>
      <LinkHead
        part={part}
        icon={SIGNS[shape]}
        label={SITES[kind].name}
        status={state.is === "loading" ? "Loading" : addressShown(href)}
      >
        {isShown && (
          <MenuItem icon={EyeOff} onClick={() => setPlayer("card")}>
            {`Stop showing the ${WHAT[shape]}`}
          </MenuItem>
        )}
      </LinkHead>
      <PlayerRoom
        kind={kind}
        frame={frame}
        href={href}
        picture={picture === null ? null : links.picture(picture)}
        player={player}
        isOffered={isOffered}
        around={() => inText(part)}
        onPlayer={setPlayer}
      />
      {state.is === "unreachable" && (
        <Note action="Try again" onAction={links.again}>
          {UNREACHABLE}
        </Note>
      )}
    </Drawn>
  );
}
