import { useCallback, useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";

import { errorCode } from "@/api/errors";
import type { AiConversationId, AiTurn, AiTurnId } from "@/api/types";
import { Button, Skeleton, VisuallyHidden } from "@/ui";

import { focusStill } from "@/lib/focus";
import { useAsk, useStop, type Heard, type Question } from "./ask";
import { Field } from "./field";
import { isRunning, useLiveTurn, useTurns } from "./queries";
import type { Running } from "./running";
import { Asked, Turn, Waiting } from "./turn";
import { refusalWords } from "./words";

export interface TalkProps {
  /** `null`: nothing is asked yet, and the first question begins a conversation. */
  talk: AiConversationId | null;
  onTalk: (talk: AiConversationId) => void;
  /** Somebody opens another one, or begins a new one. */
  onOpen: (talk: AiConversationId | null) => void;
  field: RefObject<HTMLTextAreaElement | null>;
  /** The question of the reader that is being answered, in whichever conversation. */
  running: Running | null;
  onRunning: (running: Running) => void;
}

/** What a screen reader is told about the last question. The answer itself is there to be read, and not called out. */
function said(turn: AiTurn | undefined, wasRunning: boolean): string {
  if (turn === undefined) return "";
  if (isRunning(turn)) return "Looking for an answer.";
  if (!wasRunning) return "";
  // Why there is none stands below the question, where it is read once and not twice.
  return turn.state.state === "done" ? "The answer is there." : "There is no whole answer.";
}

/**
 * Keeps the end of the conversation in view while it grows, unless the reader has scrolled away from
 * it. When older questions come in front of `first`, what was in view stays where it was.
 */
function useEndInView(first: AiTurnId | undefined, grows: unknown) {
  const box = useRef<HTMLDivElement>(null);
  const isAtEnd = useRef(true);
  const before = useRef<{ first: AiTurnId | undefined; height: number }>({ first, height: 0 });
  useLayoutEffect(() => {
    const at = box.current;
    if (at === null) return;
    const { first: was, height } = before.current;
    if (was !== undefined && first !== was) at.scrollTop += at.scrollHeight - height;
    else if (isAtEnd.current) at.scrollTop = at.scrollHeight;
    before.current = { first, height: at.scrollHeight };
  }, [first, grows]);
  const toEnd = useCallback(() => {
    isAtEnd.current = true;
  }, []);
  const onScroll = () => {
    const at = box.current;
    if (at !== null) isAtEnd.current = at.scrollHeight - at.scrollTop - at.clientHeight < 40;
  };
  return { box, onScroll, toEnd };
}

/** The questions of a conversation, the oldest first, with the last one as far as it has come. */
function useTalk(talk: AiConversationId, running: Running | null) {
  const asked = useTurns(talk);
  const here = running?.conversation_id === talk ? running : null;
  const live = useLiveTurn(here);
  const now = live.data?.turn;
  // Somebody has asked it in another tab.
  const isNew = here !== null && asked.data?.every(({ id }) => id !== here.turn_id) === true;
  const { refetch } = asked;
  useEffect(() => {
    if (isNew) void refetch();
  }, [isNew, refetch]);
  const turns = (asked.data ?? []).map((one) => (one.id === now?.id ? now : one)).toReversed();
  return { asked, turns, isLost: live.failureCount > 0 };
}

interface OpenProps {
  talk: AiConversationId;
  /** What is on its way to the server from here. */
  pending: Question | null;
  /** Whether anything is, from here or from another conversation: one goes at a time. */
  isAsking: boolean;
  ask: (question: Question) => void;
  running: Running | null;
  onNew: () => void;
}

function Turns({ talk, pending, isAsking, ask, running: asking, onNew }: OpenProps) {
  const { asked, turns, isLost } = useTalk(talk, asking);
  const last = turns.at(-1);
  const running = last !== undefined && isRunning(last);
  const [wasRunning, setWasRunning] = useState(running);
  if (running && !wasRunning) setWasRunning(true);
  const { box, onScroll, toEnd } = useEndInView(turns[0]?.id, turns);
  useEffect(toEnd, [pending, toEnd]);

  const hasOlder = asked.hasNextPage;
  const hadOlder = useRef(hasOlder);
  useLayoutEffect(() => {
    // With the last of them the button is gone, and whoever pressed it by keyboard is still here.
    if (hadOlder.current && !hasOlder && document.activeElement === document.body)
      focusStill(box.current);
    hadOlder.current = hasOlder;
  }, [hasOlder, box]);

  if (errorCode(asked.error) === "not_found") {
    return (
      <div className="as-says flex-1">
        <p role="alert">This conversation was deleted.</p>
        <Button size="sm" onClick={onNew}>
          New conversation
        </Button>
      </div>
    );
  }
  if (asked.data === undefined && asked.error !== null) {
    return (
      <div className="as-says flex-1">
        <p role="alert">{refusalWords(asked.error)}</p>
        <Button size="sm" loading={asked.isFetching} onClick={() => void asked.refetch()}>
          Try again
        </Button>
      </div>
    );
  }
  return (
    <div
      ref={box}
      onScroll={onScroll}
      tabIndex={-1}
      role="group"
      aria-label="The conversation"
      className="as-box min-h-0 flex-1 overflow-y-auto"
    >
      <VisuallyHidden>
        <span role="status">{said(last, wasRunning)}</span>
      </VisuallyHidden>
      {asked.data === undefined && (
        <div role="status" aria-label="Loading the conversation">
          <Skeleton className="w-48" />
        </div>
      )}
      {hasOlder && (
        <Button
          size="sm"
          variant="ghost"
          className="mb-3"
          loading={asked.isFetchingNextPage}
          onClick={() => void asked.fetchNextPage()}
        >
          Show earlier questions
        </Button>
      )}
      <ol className="grid gap-6">
        {turns
          // What was asked again stands where it was asked last.
          .filter(({ standing }) => standing === "kept")
          .map((turn) => (
            <Turn
              key={turn.id}
              turn={turn}
              onAgain={
                turn === last && !isAsking
                  ? () => ask({ talk, question: turn.question, instead_of: turn.id })
                  : null
              }
            />
          ))}
        {/* Once it is running it is in the list. */}
        {pending !== null && !running && <Pending question={pending.question} />}
      </ol>
      {running && isLost && (
        <p className="mt-2 text-xs text-ink-muted">The connection is gone. Trying again…</p>
      )}
    </div>
  );
}

function Pending({ question }: { question: string }) {
  return (
    <li className="grid gap-3">
      <Asked question={question} />
      <Waiting />
    </li>
  );
}

function Nothing({ pending }: { pending: Question | null }) {
  return (
    <div className="as-box min-h-0 flex-1 overflow-y-auto">
      {pending === null ? (
        <p className="text-sm text-pretty text-ink-muted">
          Ask something that is in your pages, such as “When is the rent due?”. The answer comes
          with the pages that it is from. The assistant only reads: it changes nothing.
        </p>
      ) : (
        <ol className="grid gap-6">
          <Pending question={pending.question} />
        </ol>
      )}
    </div>
  );
}

/** Asking from `talk`. What became of a question is for its own conversation, whichever is open by then. */
function useAskingIn(talk: AiConversationId | null, { onTalk, onRunning }: Heard) {
  // The conversation that the last question began, if it was asked where there was none.
  const [begun, setBegun] = useState<AiConversationId | null>(null);
  const asking = useAsk({
    onTalk: (made) => {
      setBegun(made);
      onTalk(made);
    },
    onRunning,
  });
  const ask = (question: Question) => {
    setBegun(null);
    return asking.mutateAsync(question);
  };
  const isHere = (asking.variables?.talk ?? begun) === talk;
  return {
    ask,
    /** From here or from elsewhere. */
    isAsking: asking.isPending,
    pending: asking.isPending && isHere ? asking.variables : null,
    refusal: isHere ? asking.error : null,
  };
}

/** A conversation with the field for the next question. */
export function Talk({ talk, onTalk, onOpen, field, running, onRunning }: TalkProps) {
  const { ask, isAsking, pending, refusal } = useAskingIn(talk, { onTalk, onRunning });
  const stop = useStop();
  // That it did not stop is said where that was tried, and for as long as there is something to stop.
  const tried = stop.variables;
  const isAboutThis = tried?.turn === running?.turn_id && tried?.pressedIn === talk;
  const problem = refusal ?? (isAboutThis ? stop.error : null);
  return (
    <>
      {talk === null ? (
        <Nothing pending={pending} />
      ) : (
        <Turns
          key={talk}
          talk={talk}
          pending={pending}
          isAsking={isAsking}
          ask={(question) => void ask(question).catch(() => undefined)}
          running={running}
          onNew={() => onOpen(null)}
        />
      )}
      <Field
        ref={field}
        isAsking={isAsking || stop.isPending}
        problem={problem === null ? null : refusalWords(problem)}
        onAsk={(question) => ask({ talk, question })}
        onShow={
          running === null || running.conversation_id === talk
            ? null
            : () => onOpen(running.conversation_id)
        }
        onStop={
          running === null
            ? null
            : () =>
                stop.mutate({
                  talk: running.conversation_id,
                  turn: running.turn_id,
                  pressedIn: talk,
                })
        }
      />
    </>
  );
}
