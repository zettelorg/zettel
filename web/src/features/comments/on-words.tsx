import { useCallback, useEffect, useRef, useState } from "react";

import type { Inline, PageId, ThreadId } from "@/api/types";
import { type SaveState, useSaveState } from "@/editor";

import { type Place, useDesk } from "./desk";
import { BackToAll } from "./one";
import { useReader, type Who } from "./reader";
import type { Talk } from "./talk";
import type { PanelView } from "./use-comments";
import { Pale, Writing } from "./write";

/** Whether the server has everything that was typed on the page: only then it knows every letter. */
const isStored = ({ is }: SaveState): boolean =>
  is !== "saving" && is !== "unsaved" && is !== "opening";

/** Settles once the server has what was typed on the page, which is mostly at once. */
function useWhenStored(page: PageId): () => Promise<void> {
  const stored = isStored(useSaveState(page));
  const now = useRef(stored);
  const waiting = useRef<(() => void)[]>([]);
  useEffect(() => {
    now.current = stored;
    if (stored) for (const go of waiting.current.splice(0)) go();
  }, [stored]);
  return useCallback(
    () =>
      now.current
        ? Promise.resolve()
        : new Promise((resolve) => {
            waiting.current.push(resolve);
          }),
    [],
  );
}

/** Whether something is still on the screen, for what goes on after a wait. */
function useIsHere() {
  const here = useRef(true);
  useEffect(() => {
    here.current = true;
    return () => {
      here.current = false;
    };
  }, []);
  return here;
}

/** How far a comment on marked words is, until its thread is there. */
type Placing =
  | { is: "writing" }
  /** It is sent as soon as the server has everything that was typed on the page. */
  | { is: "waiting" }
  /** The words were deleted from the text meanwhile. What was typed stays in its field. */
  | { is: "words_gone" }
  | { is: "sending"; said: Inline[] };

/** What stands under the field, beside why the server refused the comment, which the desk knows. */
function noteOf(placing: Exclude<Placing, { is: "sending" }>): string | null {
  switch (placing.is) {
    case "writing":
      return null;
    case "waiting":
      return "Your comment is sent as soon as the page is saved.";
    case "words_gone":
      return "These words are no longer in the text. Copy your comment, or mark other words for it.";
  }
}

export interface OnWordsProps {
  view: Extract<PanelView, { is: "words" }>;
  who: Who;
  talk: Talk;
  onAll: () => void;
  /** The thread is there. */
  onMade: (thread: ThreadId) => void;
  onClose: () => void;
}

/**
 * The field for a comment on words that were marked in the text. They stand out there meanwhile,
 * and are followed: what others write around them, or into them, takes nothing from the comment.
 * It is sent once the page itself is saved, because the server has to know the letters. Closed
 * without sending, the text has the keyboard again, and what was typed is kept.
 */
export function OnWords({ view: { words }, who, talk, onAll, onMade, onClose }: OnWordsProps) {
  const desk = useDesk();
  const { page_id } = desk.where;
  const reader = useReader(who, undefined);
  const whenStored = useWhenStored(page_id);
  const here = useIsHere();
  const [before, setBefore] = useState<Exclude<Placing, { is: "sending" }>>({ is: "writing" });
  const place: Place = { at: "words" };
  const said = desk.sending(place);
  const placing: Placing = said === null ? before : { is: "sending", said };

  const send = async (comment: Inline[]) => {
    // Enter once more while it waits is not a second comment.
    if (placing.is === "waiting") return;
    setBefore({ is: "waiting" });
    await whenStored();
    if (!here.current) return;
    const between = talk.text?.placesOf(words) ?? null;
    setBefore({ is: between === null ? "words_gone" : "writing" });
    if (between === null) return;
    desk.send({ at: "words", between }, comment, (made) => {
      if (made.at === "begun") onMade(made.thread.id);
    });
  };

  const close = () => {
    onClose();
    talk.text?.backTo(words);
  };

  return (
    <div className="cm-panel-body">
      <BackToAll onAll={onAll} />
      <section aria-label="New comment" className="cm-thread">
        <p className="cm-about">
          on: <bdi>{words.quote}</bdi>
        </p>
        {placing.is === "sending" ? (
          <Pale text={placing.said} reader={reader} />
        ) : (
          <Writing
            place={place}
            label="Comment on the marked words"
            action="Comment"
            reader={reader}
            problem={noteOf(placing)}
            onSend={(comment) => void send(comment)}
            onClose={close}
          />
        )}
      </section>
    </div>
  );
}
