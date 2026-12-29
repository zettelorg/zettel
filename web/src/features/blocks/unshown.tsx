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

export interface UnshownProps extends LeafProps<"code"> {
  /** Why there is only the source, in one line. */
  words: string;
  /** Tries once more, where it could help: what was not fetched may come the next time. */
  again?: (() => void) | undefined;
}

/**
 * A block that should show something and cannot: its source, as any other code, and one line that
 * says so.
 */
export function Unshown({ content, sources, words, again }: UnshownProps) {
  return (
    <div className="rb-unshown">
      <CodeLeaf content={content} sources={sources} />
      <div className="rb-unshown-note">
        <span role="status">{words}</span>
        {again !== undefined && (
          <Button size="sm" variant="outline" onClick={again}>
            Try again
          </Button>
        )}
      </div>
    </div>
  );
}
