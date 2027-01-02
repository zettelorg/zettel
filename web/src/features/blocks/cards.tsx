import { EyeOff } from "lucide-react";
import { type ReactNode, useEffect, useId, useRef } from "react";

import { type Embed, embedOf } from "@/api/embed-of";
import { SITES } from "@/lib/embeds/sites";
import { focusStill } from "@/lib/focus";
import { useStore } from "@/lib/store";
import { Button, Icon } from "@/ui";
import { addressShown, LinkCard } from "@/ui/LinkCard";
import { SHAPES, WHAT } from "@/ui/shown/embed/frame";
import { PlayerRoom, SIGNS } from "@/ui/shown/embed/Player";
import { onPage, type Player, playerOf, put } from "@/ui/shown/embed/players";
import { Head } from "@/ui/shown/Head";

import { addressOf } from "./address";
import { linked } from "./inline";
import type { Card, LinkLeafProps, Playable } from "./link-leaves";
import { playersOf } from "./players";
import type { Playing } from "./sources";

/**
 * The card of a link, for a visitor: what the server found came with the page, and the picture is a file of
 * this server.
 */
export function PreviewLeaf({ content: { href, shown }, sources }: LinkLeafProps<Card>) {
  const address = addressOf(href, sources);
  return (
    address !== null && (
      <LinkCard
        href={address.href}
        title={shown.title}
        description={shown.description}
        host={shown.host}
        picture={shown.picture === null ? null : sources.file(shown.picture, "inline")}
        rel="noopener noreferrer nofollow"
      />
    )
  );
}

interface PlayedLeafProps extends LinkLeafProps<Playable> {
  /** What the block is if no site that is known here shows such a link in a frame, or no player is given here. */
  orElse: ReactNode;
}

/** What this reader has of the player of one block, for as long as the block is on the page. */
function usePlayerHere(page: Playing, frame: string): [Player, (to: Player) => void] {
  const players = playersOf(page);
  const block = useId();
  const all = useStore(players);
  useEffect(
    () => () => players.set(onPage(players.get(), (one) => one !== block)),
    [players, block],
  );
  const at = { block, frame };
  return [playerOf(all, at), (to) => players.set(put(players.get(), at, to))];
}

/**
 * A video, a map or music of another site, for a visitor: the same card as its writer sees, and the same frame after a press
 * (`ui/shown/embed`). Nothing of that site is loaded before. Only `link-leaves.tsx` asks for this file, and only for a text that
 * has such a block.
 */
export function PlayedLeaf({ orElse, ...part }: PlayedLeafProps) {
  const embed = embedOf(part.content.href);
  const { playing } = part.sources;
  if (embed === null || playing === undefined) return orElse;
  return <Played {...part} embed={embed} playing={playing} />;
}

interface PlayedProps extends LinkLeafProps<Playable> {
  embed: Embed;
  playing: Playing;
}

function Played({ content, sources, embed, playing }: PlayedProps) {
  const { href, picture } = content;
  const [player, setPlayer] = usePlayerHere(playing, embed.frame);
  const box = useRef<HTMLDivElement>(null);
  const shape = SHAPES[embed.kind];
  // Nobody writes here, so the block itself has the keyboard when nothing else of the page had it.
  const around = () => ({ text: box.current ?? document.body, giveBack: focusStill });
  return (
    <div ref={box} tabIndex={-1} className="rb-code blk-embed-read">
      <Head icon={SIGNS[shape]} label={SITES[embed.kind].name} status={addressShown(href)}>
        {player === "shown" && (
          <Button
            size="sm"
            variant="ghost"
            iconStart={<Icon icon={EyeOff} size="sm" />}
            onClick={() => setPlayer("card")}
          >
            {`Stop showing the ${WHAT[shape]}`}
          </Button>
        )}
        <span className="shrink-0 px-1.5 text-xs">{linked(href, "Open link", sources)}</span>
      </Head>
      <PlayerRoom
        {...embed}
        href={href}
        picture={picture === null ? null : sources.file(picture, "inline")}
        player={player}
        isOffered
        around={around}
        onPlayer={setPlayer}
      />
    </div>
  );
}
