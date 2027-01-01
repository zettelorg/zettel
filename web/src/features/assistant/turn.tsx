import { Link } from "@tanstack/react-router";

import type { AiLookup, AiTurn } from "@/api/types";
import { useMe } from "@/app/session";
import { Button, Spinner } from "@/ui";

import { Answer } from "./answer";
import { isRunning } from "./queries";
import { Sources } from "./sources";
import { endWords, isForAdmins, lookupWords } from "./words";

/** What somebody has asked, as they wrote it. */
export function Asked({ question }: { question: string }) {
  return (
    <p className="as-asked rounded-md bg-sunken px-3 py-2 text-sm wrap-anywhere whitespace-pre-wrap">
      {question}
    </p>
  );
}

function LookedUp({ lookups }: { lookups: readonly AiLookup[] }) {
  if (lookups.length === 0) return null;
  return (
    <ul aria-label="What it looked up" className="mb-2 grid gap-0.5 text-xs text-ink-muted">
      {lookups.map((lookup, at) => (
        // The same page can be read twice, and nothing goes from this list.
        <li key={at} className="truncate">
          {lookupWords(lookup)}
        </li>
      ))}
    </ul>
  );
}

/** While nothing is written yet. */
export function Waiting() {
  return (
    <p className="flex items-center gap-2 text-sm text-ink-muted">
      <Spinner size="sm" label={null} /> Looking for an answer…
    </p>
  );
}

function End({ turn, onAgain }: { turn: AiTurn; onAgain: (() => void) | null }) {
  const me = useMe();
  const isSilent = turn.state.state === "done" && turn.answer.length === 0;
  const words = isSilent ? "The language model said nothing." : endWords(turn.state);
  if (words === null) return null;
  return (
    <div className="as-end">
      <p>{words}</p>
      {isForAdmins(turn.state) &&
        (me.instance_role === "admin" ? (
          <Link to="/admin/assistant" className="text-accent-text hover:underline">
            Check the connection
          </Link>
        ) : (
          <p>If it goes on, tell an admin of this server.</p>
        ))}
      {onAgain !== null && (
        <Button size="sm" onClick={onAgain}>
          Try again
        </Button>
      )}
    </div>
  );
}

export interface TurnProps {
  turn: AiTurn;
  /** Asks the same again in its place. `null` where that is not possible: it is not the last one. */
  onAgain: (() => void) | null;
}

/** One question with its answer, as far as that has come. */
export function Turn({ turn, onAgain }: TurnProps) {
  const running = isRunning(turn);
  return (
    <li className="grid gap-3">
      <Asked question={turn.question} />
      <div aria-busy={running}>
        {running && <LookedUp lookups={turn.looked_up} />}
        <Answer blocks={turn.answer} sources={turn.sources} />
        {running && turn.answer.length === 0 && <Waiting />}
        {!running && <Sources turn={turn} />}
        <End turn={turn} onAgain={onAgain} />
      </div>
    </li>
  );
}
