import { useMutation, useQueryClient } from "@tanstack/react-query";

import { parseText } from "@/api/boundary";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import { talkKeys } from "@/api/talk-keys";
import type { AiConversationId, AiTurnId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { dayHere } from "@/lib/day";

import { TALK, TALKS, TURN } from "./queries";
import type { Running } from "./running";

export interface Question {
  /** `null` begins a conversation with it. */
  talk: AiConversationId | null;
  question: string;
  /** The last question of the conversation, to ask this in its place. */
  instead_of?: AiTurnId;
}

/** As long as the name of a conversation is in the list of them. */
const LONGEST_TITLE = 80;

/** What a conversation is called that begins with this question: its first line. */
export function titleOf(question: string): string {
  const words = question.trim().replace(/\s+/gu, " ");
  const letters = Array.from(words);
  return letters.length <= LONGEST_TITLE
    ? words
    : `${letters.slice(0, LONGEST_TITLE).join("").trimEnd()}…`;
}

/** Who hears of what a question brings with it, also when the panel is closed by then. */
export interface Heard {
  /**
   * A conversation was made for the question, also if that was refused then: the next try is asked
   * in the same one.
   */
  onTalk: (talk: AiConversationId) => void;
  /** It is being answered. */
  onRunning: (running: Running) => void;
}

/** Asks something, and is done when the question is among those of its conversation. */
export function useAsk({ onTalk, onRunning }: Heard) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: async ({ talk, question, instead_of }: Question) => {
      const conversation = talk ?? (await begin(question));
      if (talk === null) onTalk(conversation);
      const path = { workspace_id: id, conversation_id: conversation };
      // The server knows only which day it is in UTC.
      const today = parseText("Day", dayHere());
      const body = {
        question,
        ...(today !== null && { today }),
        ...(instead_of !== undefined && { instead_of }),
      };
      try {
        const now = await request(`POST ${TALK}/turns`, { path, body });
        client.setQueryData(talkKeys.turn(id, conversation, now.turn.id), now);
        onRunning({ ...path, turn_id: now.turn.id });
      } finally {
        // Also after a refusal: somebody has asked there from another tab, and this is not the last question any more.
        await client.invalidateQueries({ queryKey: talkKeys.one(id, conversation) });
      }
    },
    // A refusal can mean that the assistant is another one by now, or none.
    onSettled: () =>
      Promise.all([
        client.invalidateQueries({ queryKey: talkKeys.all(id) }),
        client.invalidateQueries({ queryKey: keys.assistant(id), exact: true }),
      ]),
    meta: { handles: "form" },
  });

  async function begin(question: string): Promise<AiConversationId> {
    const body = { title: titleOf(question) };
    return (await request(`POST ${TALKS}`, { path: { workspace_id: id }, body })).id;
  }
}

interface Stopping {
  talk: AiConversationId;
  turn: AiTurnId;
  /** What was open when somebody pressed the button: it is there in every conversation. */
  pressedIn: AiConversationId | null;
}

/** Stops a question that is being answered. What came of the answer stays. */
export function useStop() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ talk, turn }: Stopping) =>
      request(`POST ${TURN}/stop`, {
        path: { workspace_id: id, conversation_id: talk, turn_id: turn },
      }),
    onSettled: (_nothing, _error, { talk }) =>
      client.invalidateQueries({ queryKey: talkKeys.one(id, talk) }),
    // The panel says it, beside the button.
    meta: { handles: "form" },
  });
}

export function useRename() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({ talk, title }: { talk: AiConversationId; title: string }) =>
      request(`PATCH ${TALK}`, {
        path: { workspace_id: id, conversation_id: talk },
        body: { title },
      }),
    onSettled: () => client.invalidateQueries({ queryKey: talkKeys.all(id) }),
    meta: { handles: "form" },
  });
}

export function useDelete() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return useMutation({
    mutationFn: (talk: AiConversationId) =>
      request(`DELETE ${TALK}`, { path: { workspace_id: id, conversation_id: talk } }),
    onSettled: () => client.invalidateQueries({ queryKey: talkKeys.all(id) }),
    meta: { handles: "form" },
  });
}
