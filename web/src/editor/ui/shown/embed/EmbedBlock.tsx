import { EyeOff, type LucideIcon, Map as MapIcon, Music, Play } from "lucide-react";
import { useEffectEvent, useLayoutEffect, useRef } from "react";
import { flushSync } from "react-dom";

import { Button, Icon, MenuItem } from "@/ui";
import { addressShown } from "@/ui/LinkCard";
import { Note } from "@/ui/shown/Note";

import { focusText } from "../../../focusText";
import { focusStill } from "@/lib/focus";
import { idOf } from "../../../flat/model";
import { AsLine, Drawn, LinkHead } from "../link/LinkHead";
import type { ShownLinkProps } from "../link/ShownLink";
import { embedState, foundOf } from "../link/states";
import { useFollowed } from "../link/useLinkNews";
import type { Embed } from "./embedOf";
import {
  ALLOWS,
  REFERRERS,
  sandboxOf,
  served,
  type Served,
  type Shape,
  SHAPES,
  tells,
  WHAT,
} from "./frame";
import { type Guard, guard } from "./guard";
import { usePlayer } from "./pressed";
import { SITES } from "./sites";

export const EMBEDS_OFF = "Embeds are turned off on this server.";
export const NOT_A_KIND = "This link cannot be shown here as an embed.";
export const UNREACHABLE = "The server did not say whether it shows embeds.";

const ICONS: Record<Shape, LucideIcon> = { video: Play, map: MapIcon, player: Music };

/** What the reader of a block is told when its player was closed for them. */
export const TOOK_KEYBOARD =
  "It was closed because it took the keyboard while you were elsewhere on the page.";
/** Why a player opens nothing, where it opens nothing. A link of ours stands beside it. */
export const NO_TABS: Record<Served, string | null> = {
  secure: null,
  plain: "A player opens no tab on a server without https.",
  app: "A player opens no tab in the desktop app.",
};

interface ShownProps {
  embed: Embed;
  part: ShownLinkProps;
  /** The watch over the frame while it is drawn, and `null` when it is gone. */
  onGuard: (guard: Guard | null) => void;
  /** It took the keyboard from the reader. */
  onTaken: () => void;
}

/**
 * The frame of the other site, in its room. Its address is the one that `embedOf` made, and nothing
 * else is ever put there. The page never gives it the keyboard: the reader does, with a press in
 * it or with the Tab key, which also leads out of it again. One that takes the keyboard while the
 * reader is elsewhere is closed (`guard`).
 */
function Shown({ embed, part, onGuard, onTaken }: ShownProps) {
  const { editor, href } = part;
  const room = useRef<HTMLDivElement>(null);
  const frame = useRef<HTMLIFrameElement>(null);
  const shield = useRef<HTMLButtonElement>(null);
  const taken = useEffectEvent(onTaken);
  const watched = useEffectEvent(onGuard);
  // Before anything else happens: whoever asked for the frame enters it in the same breath.
  useLayoutEffect(() => {
    const [inRoom, inFrame, over] = [room.current, frame.current, shield.current];
    if (inRoom === null || inFrame === null || over === null) return undefined;
    const watch = guard({
      frame: inFrame,
      room: inRoom,
      shield: over,
      text: editor.view.dom,
      onTaken: taken,
      giveBack: (to) => {
        if (editor.isDestroyed) return;
        if (to === editor.view.dom) focusText(editor);
        else focusStill(to);
      },
    });
    watched(watch);
    return () => {
      watched(null);
      watch.stop();
    };
  }, [editor]);
  const { name, referrer } = SITES[embed.kind];
  const shape = SHAPES[embed.kind];
  return (
    <div
      ref={room}
      role="group"
      aria-label={`${name}: ${addressShown(href)}`}
      tabIndex={-1}
      className="blk-embed-room"
      data-shape={shape}
    >
      <button
        ref={shield}
        type="button"
        tabIndex={-1}
        title={`Use the ${WHAT[shape]}`}
        aria-label={`Use the ${WHAT[shape]}`}
        className="blk-embed-shield"
      />
      <iframe
        ref={frame}
        src={embed.frame}
        title={`${name}: ${addressShown(href)}`}
        sandbox={sandboxOf(embed.kind, served())}
        allow={ALLOWS[embed.kind]}
        referrerPolicy={REFERRERS[referrer]}
        loading="lazy"
        className="blk-embed-frame"
      />
    </div>
  );
}

interface AskProps {
  embed: Embed;
  part: ShownLinkProps;
  /** Why it is a card again, if it was closed for the reader. */
  why: string | null;
  /** `null` while the server has not said that it shows embeds. */
  onPress: (() => void) | null;
}

/**
 * What stands in the room of the frame until the reader asks for it: ours, all of it. The picture is
 * one that this server has of what the link leads to, when it has one.
 */
function Ask({ embed, part, why, onPress }: AskProps) {
  const { href, links } = part;
  const offers = useFollowed(links.offers);
  const previews = useFollowed(links.previews);
  const picture = foundOf({ offers, previews }, href)?.picture ?? null;
  const shape = SHAPES[embed.kind];
  return (
    <div className="blk-embed-room" data-shape={shape}>
      {picture !== null && (
        <img
          src={links.picture(picture)}
          alt=""
          loading="lazy"
          decoding="async"
          className="blk-embed-picture"
        />
      )}
      <div className="blk-embed-ask">
        {why !== null && <p role="status">{why}</p>}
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
    </div>
  );
}

/**
 * A link of ours to the address, where the player can open no tab: on a server that was not reached
 * safely. It opens in a tab that knows nothing of this one.
 */
function OwnLink({ href }: { href: string }) {
  const why = NO_TABS[served()];
  if (why === null) return null;
  return (
    <p className="blk-link-why">
      {why}{" "}
      <a href={href} target="_blank" rel="noopener noreferrer">
        Open the link
      </a>
    </p>
  );
}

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
  const state = embedState({ offers }, href);
  const frame = "embed" in state ? state.embed.frame : "";
  const block = idOf(node);
  const [player, setPlayer] = usePlayer(editor, block === null ? null : { block, frame });
  const watch = useRef<Guard | null>(null);
  if (state.is === "off") return <AsLine>{EMBEDS_OFF}</AsLine>;
  if (state.is === "unknown") return <AsLine>{NOT_A_KIND}</AsLine>;
  const { embed } = state;
  const shape = SHAPES[embed.kind];
  const isShown = player === "shown" && state.is === "offered";
  // Only this press puts the reader into the player: a block that is drawn anew for another reason,
  // as when somebody else moves it, has its frame again and nobody in it.
  const press = () => {
    flushSync(() => setPlayer("shown"));
    watch.current?.enter();
  };
  const onGuard = (guard: Guard | null) => {
    watch.current = guard;
  };
  // At once, and not when the page is drawn next: the keys that follow are the reader's.
  const close = () => flushSync(() => setPlayer("closed"));
  return (
    <Drawn part={part} state={isShown ? "shown" : state.is}>
      <LinkHead
        part={part}
        icon={ICONS[shape]}
        label={SITES[embed.kind].name}
        status={state.is === "loading" ? "Loading" : addressShown(href)}
      >
        {isShown && (
          <MenuItem icon={EyeOff} onClick={() => setPlayer("card")}>
            {`Stop showing the ${WHAT[shape]}`}
          </MenuItem>
        )}
      </LinkHead>
      {isShown ? (
        <>
          <Shown key={embed.frame} embed={embed} part={part} onGuard={onGuard} onTaken={close} />
          <OwnLink href={href} />
        </>
      ) : (
        <Ask
          embed={embed}
          part={part}
          why={player === "closed" ? TOOK_KEYBOARD : null}
          onPress={state.is === "offered" ? press : null}
        />
      )}
      {state.is === "unreachable" && (
        <Note action="Try again" onAction={links.again}>
          {UNREACHABLE}
        </Note>
      )}
    </Drawn>
  );
}
