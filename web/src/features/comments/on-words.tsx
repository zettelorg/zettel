import { useEffect, useRef, useState } from "react";

import type { ThreadId } from "@/api/types";
import { type Opening, type SaveState, useSaveState } from "@/editor";
import { isFocusFree } from "@/lib/focus-free";
import { Button } from "@/ui";

import { type OnWords, useDesk, type Written } from "./desk";
import { BackToAll } from "./one";
import { useReader, type Who } from "./reader";
import { Said } from "./said";
import type { Talk } from "./talk";
import type { PanelView } from "./use-comments";
import { Pale, Writing } from "./write";

/** Whether the server has everything that was typed on the page: only then it knows every letter. */
const isStored = ({ is }: SaveState): boolean =>
  is !== "saving" && is !== "unsaved" && is !== "opening";

/** How far a comment on marked words is, until its thread is there. */
type Placing =
  | { is: "writing" }
  /** It goes as soon as the server has everything that was typed on the page. Nobody writes in it meanwhile. */
  | { is: "waiting"; written: Written }
  /** The words were deleted from the text meanwhile. What was typed is in its field. */
  | { is: "words_gone" };

const GONE =
  "These words are no longer in the text. Copy your comment, or mark other words for it.";

/** What stands under the field. What was typed for other words, and sent, may have been refused before. */
function problemOf(placing: Placing, refused: string | null, opening: Opening): string | null {
  if (placing.is === "words_gone") return GONE;
  return refused !== null && opening === "asked"
    ? `When you sent this before: ${refused}`
    : refused;
}

/** Takes the focus from the field that has gone, if nobody has gone on to something else. */
const focused = (place: HTMLElement | null): void => {
  if (isFocusFree()) place?.focus();
};

export interface OnWordsProps {
  view: Extract<PanelView, { is: "words" }>;
  place: OnWords;
  who: Who;
  talk: Talk;
  onAll: () => void;
  /** The thread is there. Whoever sent the comment can be somewhere else by then. */
  onMade: (thread: ThreadId) => void;
  onClose: () => void;
}

/**
 * The field for a comment on words that were marked in the text. They stand out there meanwhile,
 * and are followed: what others write around them, or into them, takes nothing from the comment.
 * It is sent once the page itself is saved, because the server has to know the letters. Until then
 * it is shown as it will be sent, with the way back to its field. Closed without sending, the text
 * has the keyboard again, and what was typed is kept.
 */
export function WordsField({ view, place, who, talk, onAll, onMade, onClose }: OnWordsProps) {
  const { words } = view;
  const desk = useDesk();
  const reader = useReader(who, undefined);
  const stored = isStored(useSaveState(desk.where.page_id));
  const [placing, setPlacing] = useState<Placing>({ is: "writing" });
  const [opening, setOpening] = useState<Opening>("asked");
  const sending = desk.sending(place);
  const refused = desk.problem(place);

  const go = (written: Written) => {
    const between = talk.text?.placesOf(words) ?? null;
    setPlacing({ is: between === null ? "words_gone" : "writing" });
    if (between === null) return;
    desk.send({ ...place, between }, written, (made) => {
      if (made.at === "begun") onMade(made.thread.id);
    });
  };
  const latest = useRef(go);
  useEffect(() => {
    latest.current = go;
  });
  useEffect(() => {
    if (stored && placing.is === "waiting") latest.current(placing.written);
  }, [stored, placing]);

  const send = (written: Written) => {
    setOpening("returned");
    if (stored) go(written);
    else setPlacing({ is: "waiting", written });
  };
  const change = () => {
    setOpening("asked");
    setPlacing({ is: "writing" });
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
        {sending !== null && <Pale text={sending} reader={reader} />}
        {sending === null && placing.is === "waiting" && (
          <div ref={focused} tabIndex={-1} className="cm-waits">
            <Said text={placing.written.said} sources={reader.sources} />
            <p role="status" className="cm-note">
              Your comment is sent as soon as the page is saved.
            </p>
            <Button size="sm" onClick={change}>
              Change it
            </Button>
          </div>
        )}
        {sending === null && placing.is !== "waiting" && (
          <Writing
            place={place}
            label="Comment on the marked words"
            action="Comment"
            reader={reader}
            opening={opening}
            problem={problemOf(placing, refused, opening)}
            onSend={send}
            onClose={close}
          />
        )}
      </section>
    </div>
  );
}
