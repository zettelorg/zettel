import { type LucideIcon, Map as MapIcon, Music, Play } from "lucide-react";
import { useEffectEvent, useLayoutEffect, useRef } from "react";
import { flushSync } from "react-dom";

import { type EmbedKind, SITES } from "@/lib/embeds/sites";

import { Button } from "../../Button";
import { Icon } from "../../Icon";
import { addressShown } from "../../LinkCard";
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
import { type Guard, guard, type Guarded } from "./guard";
import type { Player } from "./players";

import "./embed.css";

/** The sign of each shape, in the head of its block and on the button that shows it. */
export const SIGNS: Record<Shape, LucideIcon> = { video: Play, map: MapIcon, player: Music };

/** What the reader of a block is told when its player was closed for them. */
export const TOOK_KEYBOARD =
  "It was closed because it took the keyboard while you were elsewhere on the page.";
/** Why a player opens nothing, where it opens nothing. A link of ours stands beside it. */
export const NO_TABS: Record<Served, string | null> = {
  secure: null,
  plain: "A player opens no tab on a server without https.",
  app: "A player opens no tab in the desktop app.",
};

/** What is around the player on its page, which has the keyboard while the reader is elsewhere. */
export type Around = Pick<Guarded, "text" | "giveBack">;

interface Showing {
  kind: EmbedKind;
  /** The address that `embedOf` made of the link, and nothing else. */
  frame: string;
  /** The link itself. */
  href: string;
}

interface ShownProps extends Showing {
  around: () => Around;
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
function Shown({ kind, frame: address, href, around, onGuard, onTaken }: ShownProps) {
  const room = useRef<HTMLDivElement>(null);
  const frame = useRef<HTMLIFrameElement>(null);
  const shield = useRef<HTMLButtonElement>(null);
  const taken = useEffectEvent(onTaken);
  const watched = useEffectEvent(onGuard);
  const surroundings = useEffectEvent(around);
  // Before anything else happens: whoever asked for the frame enters it in the same breath.
  useLayoutEffect(() => {
    const [inRoom, inFrame, over] = [room.current, frame.current, shield.current];
    if (inRoom === null || inFrame === null || over === null) return undefined;
    const watch = guard({
      frame: inFrame,
      room: inRoom,
      shield: over,
      ...surroundings(),
      onTaken: () => taken(),
    });
    watched(watch);
    return () => {
      watched(null);
      watch.stop();
    };
  }, []);
  const { name, referrer } = SITES[kind];
  const shape = SHAPES[kind];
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
        src={address}
        title={`${name}: ${addressShown(href)}`}
        sandbox={sandboxOf(kind, served())}
        allow={ALLOWS[kind]}
        referrerPolicy={REFERRERS[referrer]}
        loading="lazy"
        className="blk-embed-frame"
      />
    </div>
  );
}

interface AskProps {
  kind: EmbedKind;
  picture: string | null;
  /** Why it is a card again, if it was closed for the reader. */
  why: string | null;
  /** `null` while it cannot be shown. */
  onPress: (() => void) | null;
}

/**
 * What stands in the room of the frame until the reader asks for it: ours, all of it. The picture is
 * one that this server has of what the link leads to, when it has one.
 */
function Ask({ kind, picture, why, onPress }: AskProps) {
  const shape = SHAPES[kind];
  return (
    <div className="blk-embed-room" data-shape={shape}>
      {picture !== null && (
        <img src={picture} alt="" loading="lazy" decoding="async" className="blk-embed-picture" />
      )}
      <div className="blk-embed-ask">
        {why !== null && <p role="status">{why}</p>}
        <Button
          variant="primary"
          iconStart={<Icon icon={SIGNS[shape]} size="sm" />}
          disabled={onPress === null}
          focusableWhenDisabled
          onClick={() => onPress?.()}
        >
          {`Show the ${WHAT[shape]}`}
        </Button>
        <p>{tells(kind)}</p>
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
    <p className="blk-embed-why">
      {why}{" "}
      <a href={href} target="_blank" rel="noopener noreferrer">
        Open the link
      </a>
    </p>
  );
}

export interface PlayerRoomProps extends Showing {
  /** A picture of this server of what the link leads to, or `null`. */
  picture: string | null;
  player: Player;
  /** Whether the server shows such players. Until it has said so, nothing can be asked for. */
  isOffered: boolean;
  around: () => Around;
  onPlayer: (to: Player) => void;
}

/**
 * The room of a player, for whoever writes a page and for whoever only reads it: a button and words of ours, and the
 * frame of the other site once the reader has pressed that. **The one place that makes such a frame.** Nothing of that site is
 * loaded before the press, which each reader makes for themselves and anew with every visit of the page.
 */
export function PlayerRoom({
  picture,
  player,
  isOffered,
  around,
  onPlayer,
  ...one
}: PlayerRoomProps) {
  const watch = useRef<Guard | null>(null);
  // Only this press puts the reader into the player: a block that is drawn anew for another reason,
  // as when somebody else moves it, has its frame again and nobody in it.
  const press = () => {
    flushSync(() => onPlayer("shown"));
    watch.current?.enter();
  };
  const onGuard = (guard: Guard | null) => {
    watch.current = guard;
  };
  // At once, and not when the page is drawn next: the keys that follow are the reader's.
  const close = () => flushSync(() => onPlayer("closed"));
  if (player === "shown" && isOffered) {
    return (
      <>
        <Shown key={one.frame} {...one} around={around} onGuard={onGuard} onTaken={close} />
        <OwnLink href={one.href} />
      </>
    );
  }
  return (
    <Ask
      kind={one.kind}
      picture={picture}
      why={player === "closed" ? TOOK_KEYBOARD : null}
      onPress={isOffered ? press : null}
    />
  );
}
