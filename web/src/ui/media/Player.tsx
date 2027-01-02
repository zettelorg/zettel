import "./player.css";

import { type KeyboardEvent, useState } from "react";

/** What a browser plays. */
export type Played = "audio" | "video";

export const UNPLAYED = "This browser cannot play this file. It can be downloaded.";

export interface PlayerProps {
  kind: Played;
  /** The address of the file on this server, which says itself what it is and gives any part of it. */
  src: string;
  name: string;
  onKeyDown?: (event: KeyboardEvent) => void;
}

/**
 * A film or a sound that somebody has uploaded, with the browser's own controls. Nothing of it is loaded before it is
 * pressed but how long it is and its first picture, and nothing plays by itself. A film keeps its room from the start,
 * whatever its shape, so that the text below does not move when that is known.
 *
 * What is in the file is a stranger's, but the element shows pictures and plays sound, and runs nothing.
 */
export function Player({ kind: Kind, src, name, onKeyDown }: PlayerProps) {
  const [failed, setFailed] = useState<string | null>(null);
  if (failed === src) {
    return (
      <p role="status" className="player-none">
        {UNPLAYED}
      </p>
    );
  }
  return (
    <Kind
      className="player"
      controls
      playsInline={Kind === "video" ? true : undefined}
      preload="metadata"
      src={src}
      aria-label={name}
      onKeyDown={onKeyDown}
      onError={() => setFailed(src)}
    />
  );
}

/** What a file of this kind is played as, if it can be. */
export const playedAs = (kind: string | undefined): Played | null =>
  kind === "audio" || kind === "video" ? kind : null;
