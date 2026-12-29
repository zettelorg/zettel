import "./diagram.css";

import { useState } from "react";

import { Dialog } from "../../Dialog";
import { addressOf, type Drawing } from "./draw";

/** The picture as wide as the window lets it be. A click shows it as large as it is, to scroll in. */
function Large({ drawing }: { drawing: Drawing }) {
  const [isWhole, setWhole] = useState(true);
  const { name, width, height } = drawing;
  return (
    <button
      type="button"
      className="blk-diagram-large"
      aria-label={isWhole ? `${name}. Show it larger.` : `${name}. Show all of it.`}
      data-whole={isWhole || undefined}
      style={{ inlineSize: isWhole ? "100%" : `max(${width}px, 200%)` }}
      onClick={() => setWhole(!isWhole)}
    >
      <img src={addressOf(drawing)} width={width} height={height} alt={name} draggable={false} />
    </button>
  );
}

/**
 * A diagram where it stands in a text, for whoever writes the page and for whoever only reads it. A
 * click makes it large. It is an image and nothing else: `addressOf` says why.
 */
export function Picture({ drawing }: { drawing: Drawing }) {
  const { name, width, height } = drawing;
  return (
    <Dialog
      title={name}
      className="max-w-[min(96vw,100rem)]"
      trigger={
        <button type="button" className="blk-diagram" aria-label={`${name}. Show it large.`}>
          <img src={addressOf(drawing)} width={width} height={height} alt="" draggable={false} />
        </button>
      }
    >
      <Large drawing={drawing} />
    </Dialog>
  );
}
