import { useCallback, useEffect, useMemo, useRef, useState, type RefObject } from "react";

import type { AiConversationId, AiTurn } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Button, Skeleton, VisuallyHidden } from "@/ui";

import { useAsk, useStop, type Question } from "./ask";
import { Field } from "./field";
import { isRunning, useLiveTurn, useTurns, type Running } from "./queries";
import { Asked, Turn, Waiting } from "./turn";
import { refusalWords } from "./words";

export interface TalkProps {
  /** `null`: nothing is asked yet, and the first question begins a conversation. */
  talk: AiConversationId | null;
  onTalk: (talk: AiConversationId) => void;
  field: RefObject<HTMLTextAreaElement | null>;
  /** The question of the reader that is being answered, in whichever conversation. */
  running: Running | null;
  onRunning: (running: Running | null) => void;
}

/** What a screen reader is told about the last question. The answer itself is there to be read, and not called out. */
function said(turn: AiTurn | undefined, wasRunning: boolean): string {
  if (turn === undefined) return "";
  if (isRunning(turn)) return "Looking for an answer.";
  if (!wasRunning) return "";
  // Why there is none stands below the question, where it is read once and not twice.
  return turn.state.state === "done" ? "The answer is there." : "There is no whole answer.";
}

/** Keeps the end of the conversation in view while it grows, unless the reader has scrolled away from it. */
function useEndInView(grows: unknown) {
  const box = useRef<HTMLDivElement>(null);
  const isAtEnd = useRef(true);
  useEffect(() => {
    const at = box.current;
    if (at !== null && isAtEnd.current) at.scrollTop = at.scrollHeight;
  }, [grows]);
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
function useTalk(talk: AiConversationId, onRunning: TalkProps["onRunning"]) {
  const { id } = useWorkspace();
  const asked = useTurns(talk);
  const last = asked.data?.[0];
  const turn = last !== undefined && isRunning(last) ? last.id : null;
  const running = useMemo<Running | null>(
    () => (turn === null ? null : { workspace_id: id, conversation_id: talk, turn_id: turn }),
    [id, talk, turn],
  );
  const live = useLiveTurn(running);
  const now = live.data?.turn;
  const hasEnded = now !== undefined && !isRunning(now);
  const { refetch } = asked;
  // The list has it as it ended: from then on the live one is not needed.
  useEffect(() => {
    if (hasEnded) void refetch();
  }, [hasEnded, refetch]);
  const isKnown = asked.data !== undefined;
  useEffect(() => {
    if (isKnown) onRunning(hasEnded ? null : running);
  }, [onRunning, running, hasEnded, isKnown]);
  const turns = (asked.data ?? [])
    .map((one) => (now !== undefined && one.id === turn ? now : one))
    .toReversed();
  return { asked, turns, isLost: live.failureCount > 0 };
}

interface OpenProps {
  talk: AiConversationId;
  /** What is on its way to the server. */
  pending: Question | null;
  ask: (question: Question) => void;
  onRunning: TalkProps["onRunning"];
}

function Turns({ talk, pending, ask, onRunning }: OpenProps) {
  const { asked, turns, isLost } = useTalk(talk, onRunning);
  const last = turns.at(-1);
  const running = last !== undefined && isRunning(last);
  const [wasRunning, setWasRunning] = useState(running);
  if (running && !wasRunning) setWasRunning(true);
  const { box, onScroll, toEnd } = useEndInView(turns);
  useEffect(toEnd, [pending, toEnd]);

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
      {asked.hasNextPage && (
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
                turn === last && pending === null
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

/** A conversation with the field for the next question. */
export function Talk({ talk, onTalk, field, running, onRunning }: TalkProps) {
  const asking = useAsk({ onTalk, onRunning });
  const stop = useStop();
  const pending = asking.isPending ? asking.variables : null;
  const problem = asking.error ?? stop.error;
  return (
    <>
      {talk === null ? (
        <Nothing pending={pending} />
      ) : (
        <Turns
          key={talk}
          talk={talk}
          pending={pending}
          ask={(question) => asking.mutate(question)}
          onRunning={onRunning}
        />
      )}
      <Field
        ref={field}
        isAsking={asking.isPending || stop.isPending}
        problem={problem === null ? null : refusalWords(problem)}
        onAsk={(question) => asking.mutateAsync({ talk, question })}
        onStop={
          running === null
            ? null
            : () => stop.mutate({ talk: running.conversation_id, turn: running.turn_id })
        }
      />
    </>
  );
}
