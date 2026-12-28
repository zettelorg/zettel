import { EyeOff, type LucideIcon, Map as MapIcon, Music, Play } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { Button, Icon, MenuItem } from "@/ui";
import { addressShown } from "@/ui/LinkCard";

import { idOf } from "../../../flat/model";
import { Note } from "../html/Asks";
import { AsLine, Drawn, LinkHead } from "../link/LinkHead";
import type { ShownLinkProps } from "../link/ShownLink";
import { embedState, foundOf } from "../link/states";
import { useFollowed } from "../link/useLinkNews";
import type { Embed } from "./embedOf";
import { ALLOWS, REFERRERS, SANDBOX, type Shape, SHAPES, tells, WHAT } from "./frame";
import { usePressed } from "./pressed";
import { SITES } from "./sites";

export const EMBEDS_OFF = "Embeds are turned off on this server.";
export const NOT_A_KIND = "This link cannot be shown here as an embed.";
export const UNREACHABLE = "The server did not say whether it shows embeds.";

const ICONS: Record<Shape, LucideIcon> = { video: Play, map: MapIcon, player: Music };

interface FrameProps {
  embed: Embed;
  href: string;
  /** Whether the reader has just asked for it, here: the keyboard goes where their button was. */
  isAsked: boolean;
}

/**
 * The frame of the other site. Its address is the one that `embedOf` made, and nothing else is
 * ever put there. The keyboard goes into it when the reader has asked for it, as it was on the
 * button that asked; the Tab key leads out of it again, to what stands before and after it on the
 * page. A frame that is drawn anew for another reason, as when somebody else moves its block,
 * takes the keyboard from nobody.
 */
function Frame({ embed, href, isAsked }: FrameProps) {
  const frame = useRef<HTMLIFrameElement>(null);
  useEffect(() => {
    if (isAsked) frame.current?.focus();
  }, [isAsked]);
  const { name, referrer } = SITES[embed.kind];
  return (
    <iframe
      ref={frame}
      src={embed.frame}
      title={`${name}: ${addressShown(href)}`}
      sandbox={SANDBOX}
      allow={ALLOWS[embed.kind]}
      referrerPolicy={REFERRERS[referrer]}
      loading="lazy"
      className="blk-embed-frame"
    />
  );
}

interface AskProps {
  embed: Embed;
  /** A picture on this server of what the link leads to, when the server has one. */
  picture: string | null;
  /** `null` while the server has not said that it shows embeds. */
  onPress: (() => void) | null;
}

/** What stands in the room of the frame until the reader asks for it: ours, all of it. */
function Ask({ embed, picture, onPress }: AskProps) {
  const shape = SHAPES[embed.kind];
  return (
    <>
      {picture !== null && (
        <img src={picture} alt="" loading="lazy" decoding="async" className="blk-embed-picture" />
      )}
      <div className="blk-embed-ask">
        <Button
          variant="primary"
          iconStart={<Icon icon={ICONS[shape]} size="sm" />}
          disabled={onPress === null}
          focusableWhenDisabled
          onClick={() => onPress?.()}
        >
          {`Show the ${WHAT[shape]}`}
        </Button>
        <p>{tells(embed.kind)}</p>
      </div>
    </>
  );
}

/**
 * A link to a video, a map or the like, with what the other site shows of it in a frame. Nothing
 * of that site is loaded until the reader of the page asks for it, each for themselves and anew
 * with every visit of the page: until then a picture stands there that this server has, and words
 * of ours that say what asking tells the other site. What it is and where it leads stands above the
 * frame, whatever the frame shows.
 */
export function EmbedBlock(part: ShownLinkProps) {
  const { href, links, editor, node } = part;
  const offers = useFollowed(links.offers);
  const previews = useFollowed(links.previews);
  const state = embedState({ offers }, href);
  const frame = "embed" in state ? state.embed.frame : "";
  const [isPressed, setPressed] = usePressed(editor, `${idOf(node) ?? ""} ${frame}`);
  const [isAsked, setAsked] = useState(false);
  if (state.is === "off") return <AsLine>{EMBEDS_OFF}</AsLine>;
  if (state.is === "unknown") return <AsLine>{NOT_A_KIND}</AsLine>;
  const { embed } = state;
  const shape = SHAPES[embed.kind];
  const picture = foundOf({ previews }, href)?.picture ?? null;
  const isShown = isPressed && state.is === "offered";
  const press = () => {
    setAsked(true);
    setPressed(true);
  };
  return (
    <Drawn part={part} state={isShown ? "shown" : state.is}>
      <LinkHead
        part={part}
        icon={ICONS[shape]}
        label={SITES[embed.kind].name}
        status={state.is === "loading" ? "Loading" : addressShown(href)}
      >
        {isShown && (
          <MenuItem icon={EyeOff} onClick={() => setPressed(false)}>
            {`Stop showing the ${WHAT[shape]}`}
          </MenuItem>
        )}
      </LinkHead>
      <div className="blk-embed-room" data-shape={shape}>
        {isShown ? (
          <Frame key={embed.frame} embed={embed} href={href} isAsked={isAsked} />
        ) : (
          <Ask
            embed={embed}
            picture={picture === null ? null : links.picture(picture)}
            onPress={state.is === "offered" ? press : null}
          />
        )}
      </div>
      {state.is === "unreachable" && (
        <Note action="Try again" onAction={links.again}>
          {UNREACHABLE}
        </Note>
      )}
    </Drawn>
  );
}
