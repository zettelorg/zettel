import type { ReactNode } from "react";

import { Button, Skeleton } from "@/ui";

import { CodeLeaf, type LeafProps } from "./leaves";

interface WaitingProps {
  /** For a screen reader. It begins with "Loading". */
  name: string;
  /** Which box of the stylesheet it is. */
  room: "rb-diagram-waiting" | "rb-html-waiting";
  /** In pixels, where it is known how high what comes will be. */
  height?: number;
}

/**
 * In the place of what a block shows while that is on its way. The source is not shown meanwhile, so
 * nobody sees it turn into something else.
 */
export function Waiting({ name, room, height }: WaitingProps) {
  return (
    <div className="rb-code" role="status" aria-label={name} aria-busy="true">
      <div className={room} style={height === undefined ? undefined : { blockSize: height }}>
        <Skeleton shape="block" className="rb-waiting" />
      </div>
    </div>
  );
}

/** Why a block that shows something is its source here, as code. Every reason there is, is one of these. */
export type Why =
  /**
   * Two versions are compared, and the block is not the same in both. A picture does not say what
   * changed in it, so the reader has the source, and one button to see what it shows instead.
   */
  | { is: "changed"; isShown: boolean; shows: string; turn: () => void }
  /** What shows it was not fetched. It may come the next time. */
  | { is: "lost"; again: () => void }
  /** Its source has a mistake in it. Nobody can change that here, so there is nothing to try. */
  | { is: "mistaken" };

/** The one button of such a block, if its reason has one. */
function wayOf(why: Why): { label: string; press: () => void } | null {
  switch (why.is) {
    case "changed":
      return { label: why.isShown ? "Show the source" : why.shows, press: why.turn };
    case "lost":
      return { label: "Try again", press: why.again };
    case "mistaken":
      return null;
  }
}

export interface UnshownProps extends LeafProps<"code"> {
  why: Why;
  /** The reason, in one line. */
  words: string;
  /** What the block shows, for a reader who asked for that. */
  children?: ReactNode;
}

/**
 * A block that shows something, as its source: as any other code, with one line that says why. This
 * is the one place that makes a source of such a block, whatever the reason.
 */
export function Unshown({ content, sources, why, words, children }: UnshownProps) {
  const way = wayOf(why);
  const isShown = why.is === "changed" && why.isShown;
  return (
    <div className="rb-unshown">
      {isShown ? children : <CodeLeaf content={content} sources={sources} />}
      <div className="rb-unshown-note">
        {/* What went wrong is said to a screen reader when it happens. That a block changed is not news. */}
        {!isShown && <span role={why.is === "changed" ? undefined : "status"}>{words}</span>}
        {way !== null && (
          <Button size="sm" variant="outline" onClick={way.press}>
            {way.label}
          </Button>
        )}
      </div>
    </div>
  );
}
