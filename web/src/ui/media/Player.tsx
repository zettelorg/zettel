import "./player.css";

import { type KeyboardEvent, useState } from "react";

import { Button } from "../Button";

/** What a browser plays. */
export type Played = "audio" | "video";

/** What the element says of an error of the network (`MediaError.MEDIA_ERR_NETWORK`): it had begun, and the rest did not come. */
const NETWORK = 2;

export const CUT_OFF = "This file could not be loaded to its end.";
/** An element says the same of a file that the server did not give and of one that the browser does not know. */
export const UNPLAYED = "This file could not be played here. It can be downloaded.";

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
  const [failed, setFailed] = useState<{ src: string; isCutOff: boolean } | null>(null);
  if (failed?.src === src) {
    return (
      <div className="player-none">
        <span role="status">{failed.isCutOff ? CUT_OFF : UNPLAYED}</span>
        <Button size="sm" variant="outline" onClick={() => setFailed(null)}>
          Try again
        </Button>
      </div>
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
      onError={({ currentTarget }) =>
        setFailed({ src, isCutOff: currentTarget.error?.code === NETWORK })
      }
    />
  );
}

/** What a file of this kind is played as, if it can be. */
export const playedAs = (kind: string | undefined): Played | null =>
  kind === "audio" || kind === "video" ? kind : null;
