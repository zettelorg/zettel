import { type ReactNode, useEffect } from "react";

import { Button } from "@/ui";

import type { Lazy } from "./lazy";
import { useStore } from "./store";

interface LaterProps<Parts> {
  lazy: Lazy<Parts>;
  /** What is said when it could not be fetched. */
  lost: string;
  /** How high its room is at least, where that is not the head of a code block. */
  room?: string;
  children: (parts: Parts) => ReactNode;
}

/**
 * What stands above a block, once what draws it has been fetched: it answers no key in the text.
 * Until then its room is kept, as high as the head of a code block will be, so that the code does
 * not move when it comes. If it could not be fetched, the room says so, with a way to try again.
 */
export function Later<Parts>({ lazy, lost, room, children }: LaterProps<Parts>) {
  const fetched = useStore(lazy.state);
  useEffect(() => lazy.want(), [lazy]);
  if (fetched.is === "here") return children(fetched.parts);
  return (
    <div
      className="flex items-center gap-2 pt-1.5 pr-2 pl-2 font-sans text-xs text-ink-muted"
      style={{ minBlockSize: room }}
    >
      <div className="h-control" aria-hidden="true" />
      {fetched.is === "failed" && (
        <>
          <span role="status" className="mr-auto">
            {lost}
          </span>
          <Button size="sm" variant="ghost" onClick={lazy.demand}>
            Try again
          </Button>
        </>
      )}
    </div>
  );
}
