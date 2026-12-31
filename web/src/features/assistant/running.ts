import { useCallback, useEffect, useState } from "react";

import { parseId } from "@/api/boundary";
import type { AiConversationId, AiTurnId, WorkspaceId } from "@/api/types";
import { readStored, storedNames, writeStored } from "@/lib/storage";

/** A question that is being answered. */
export interface Running {
  workspace_id: WorkspaceId;
  conversation_id: AiConversationId;
  turn_id: AiTurnId;
}

/**
 * The questions of the reader that are being answered, at most one in each workspace. It is the one
 * place that says so, whatever the panel shows. A question ends once, so one that has ended never
 * begins again, whoever says so: a list can be older than the end.
 */
export interface Answering {
  readonly now: readonly Running[];
  readonly over: ReadonlySet<AiTurnId>;
}

/** All of `gone` have ended. */
function without({ now, over }: Answering, gone: (one: Running) => boolean): Answering {
  const ended = now.filter(gone).map(({ turn_id }) => turn_id);
  return ended.length === 0
    ? { now, over }
    : { now: now.filter((one) => !gone(one)), over: new Set([...over, ...ended]) };
}

/** `one` is being answered, and nothing else in its workspace any more. */
export function begun(state: Answering, one: Running): Answering {
  const { turn_id, workspace_id } = one;
  if (state.over.has(turn_id) || state.now.some((known) => known.turn_id === turn_id)) return state;
  const { now, over } = without(state, (known) => known.workspace_id === workspace_id);
  return { now: [...now, one], over };
}

export const ended = (state: Answering, turn: AiTurnId): Answering =>
  without(state, ({ turn_id }) => turn_id === turn);

/** The conversation is gone, with whatever was being answered in it. */
export const endedWith = (state: Answering, talk: AiConversationId): Answering =>
  without(state, ({ conversation_id }) => conversation_id === talk);

/** Under this and the workspace the question is kept for a tab that is loaded anew. */
const KEPT = "asking:";

function kept(): Running[] {
  return storedNames(KEPT, "sessionStorage").flatMap((name) => {
    const [talk, turn] = readStored(name, "sessionStorage")?.split("/") ?? [];
    const workspace_id = parseId("WorkspaceId", name.slice(KEPT.length));
    const conversation_id = parseId("AiConversationId", talk);
    const turn_id = parseId("AiTurnId", turn);
    return workspace_id === null || conversation_id === null || turn_id === null
      ? []
      : [{ workspace_id, conversation_id, turn_id }];
  });
}

/** Keeps those of `now` for a tab that is loaded anew, and no others. */
function keep(now: readonly Running[]): void {
  const names = new Map(
    now.map((one) => [`${KEPT}${one.workspace_id}`, `${one.conversation_id}/${one.turn_id}`]),
  );
  for (const name of storedNames(KEPT, "sessionStorage"))
    if (!names.has(name)) writeStored(name, null, "sessionStorage");
  for (const [name, value] of names) writeStored(name, value, "sessionStorage");
}

export function useAnswering() {
  const [state, setState] = useState<Answering>(() => ({ now: kept(), over: new Set() }));
  useEffect(() => keep(state.now), [state.now]);
  const begin = useCallback((one: Running) => setState((now) => begun(now, one)), []);
  const end = useCallback((turn: AiTurnId) => setState((now) => ended(now, turn)), []);
  const endWith = useCallback(
    (talk: AiConversationId) => setState((now) => endedWith(now, talk)),
    [],
  );
  return { now: state.now, begin, end, endWith };
}
