import { useState } from "react";

import type { ThreadId } from "@/api/types";
import type { Opening } from "@/editor";
import { isFocusFree } from "@/lib/focus-free";
import { Button } from "@/ui";

import { focusStill } from "@/lib/focus";
import { type OnWords, useDesk, type Written } from "./desk";
import { BackToAll } from "./one";
import { useReader, type Who } from "./reader";
import type { Made } from "./sending";
import { Said } from "./said";
import type { Talk } from "./talk";
import type { PanelView } from "./use-comments";
import { useWatched } from "./watched";
import { Pale, Writing } from "./write";

/** What stands under the field. What was typed for other words, and sent, may have been refused before. */
function problemOf(refused: string | null, opening: Opening): string | null {
  return refused !== null && opening === "asked"
    ? `When you sent this before: ${refused}`
    : refused;
}

/** Takes the focus from the field that has gone, if nobody has gone on to something else. */
const focused = (place: HTMLElement | null): void => {
  if (isFocusFree()) focusStill(place);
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
 * it is shown as it will be sent, with the way back to its field, and goes also when this is closed (`outbox`). Closed without sending, the text
 * has the keyboard again, and what was typed is kept.
 */
export function WordsField({ view, place, who, talk, onAll, onMade, onClose }: OnWordsProps) {
  const { words } = view;
  const desk = useDesk();
  const reader = useReader(who, undefined);
  const [opening, setOpening] = useState<Opening>("asked");
  const sending = desk.sending(place);
  const refused = desk.problem(place);

  const waiting = desk.waiting(place.draft);
  useWatched(place.draft);

  const send = (written: Written) => {
    setOpening("returned");
    const onSent = (made: Made) => {
      if (made.at === "begun") onMade(made.thread.id);
    };
    desk.send(place, written, onSent, words);
  };
  const change = () => {
    setOpening("asked");
    desk.takeBack(place.draft);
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
        {waiting !== null && (
          <div ref={focused} tabIndex={-1} className="cm-waits">
            <Said text={waiting.said} sources={reader.sources} />
            <p role="status" className="cm-note">
              Your comment is sent as soon as the page is saved.
            </p>
            <Button size="sm" onClick={change}>
              Change it
            </Button>
          </div>
        )}
        {sending === null && waiting === null && (
          <Writing
            place={place}
            label="Comment on the marked words"
            action="Comment"
            reader={reader}
            opening={opening}
            problem={problemOf(refused, opening)}
            onSend={send}
            onClose={close}
          />
        )}
      </section>
    </div>
  );
}
