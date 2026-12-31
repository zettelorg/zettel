import {
  skipToken,
  useInfiniteQuery,
  useQuery,
  useQueryClient,
  type InfiniteData,
  type QueryClient,
} from "@tanstack/react-query";
import { useEffect } from "react";

import { errorCode } from "@/api/errors";
import { joined, nextPart } from "@/api/list";
import { request } from "@/api/request";
import { talkKeys } from "@/api/talk-keys";
import type {
  AiConversationId,
  AiConversationTurns,
  AiTurn,
  AiTurnId,
  AiTurnNow,
} from "@/api/types";
import { useWorkspace } from "@/app/session";

import type { Running } from "./running";

export const TALKS = "/api/workspaces/{workspace_id}/assistant/conversations";
export const TALK = `${TALKS}/{conversation_id}` as const;
export const TURN = `${TALK}/turns/{turn_id}` as const;

/** The conversations of the reader, the one that was used last first, and which question is being answered. */
export function useTalks() {
  const { id } = useWorkspace();
  return useQuery({
    queryKey: talkKeys.all(id),
    queryFn: async ({ signal }) => {
      const list = await request(`GET ${TALKS}`, { path: { workspace_id: id } }, signal);
      return { workspace: id, talks: list.items, running: list.running };
    },
    meta: { handles: "all" },
  });
}

const newest: AiTurnId | null = null;

/** The questions of a conversation with their answers, the newest first, one part after the other. */
export function useTurns(talk: AiConversationId) {
  const { id } = useWorkspace();
  return useInfiniteQuery({
    queryKey: talkKeys.one(id, talk),
    queryFn: ({ signal, pageParam }) =>
      request(
        `GET ${TALK}`,
        {
          path: { workspace_id: id, conversation_id: talk },
          query: { after: pageParam },
        },
        signal,
      ),
    initialPageParam: newest,
    getNextPageParam: nextPart,
    select: joined,
    meta: { handles: "all" },
  });
}

/** How soon the next state of an answer is asked for, once there is one. The server waits for news. */
const AT_ONCE_MS = 30;
/** The same after a failure. */
const LATER_MS = 3000;

/** What the question is kept under that nobody has asked. */
const NOTHING = ["no-assistant-turn"] as const;

const keyOf = (asked: Running | null) =>
  asked === null
    ? NOTHING
    : talkKeys.turn(asked.workspace_id, asked.conversation_id, asked.turn_id);

/** Whether there is nothing to ask for any more: the conversation was deleted, or is not the reader's to see. */
const isGone = (error: unknown): boolean => {
  const code = errorCode(error);
  return code === "not_found" || code === "forbidden";
};

/** The question with its answer as far as that has come, for whoever only shows it. `useFollowed` asks for it. */
export function useLiveTurn(asked: Running | null) {
  return useQuery<AiTurnNow>({ queryKey: keyOf(asked), queryFn: skipToken });
}

/**
 * Asks for the answer to a question again and again until it has ended: each time with the state
 * that was seen last, so the answer comes when there is something new. A tab in the background goes
 * on asking, because the server stops a question that nobody asks about.
 *
 * `onEnd` is called once it has ended, however that was. The conversation has it by then.
 */
export function useFollowed(asked: Running, onEnd: (turn: AiTurnId) => void) {
  const client = useQueryClient();
  const key = keyOf(asked);
  const live = useQuery({
    queryKey: key,
    queryFn: ({ signal }) => {
      const seen = client.getQueryData<AiTurnNow>(key)?.revision ?? null;
      return request(`GET ${TURN}`, { path: asked, query: { seen } }, signal);
    },
    refetchInterval: ({ state }) => {
      if (isGone(state.error)) return false;
      if (state.data !== undefined && !isRunning(state.data.turn)) return false;
      return state.status === "error" || state.fetchFailureCount > 0 ? LATER_MS : AT_ONCE_MS;
    },
    refetchIntervalInBackground: true,
    staleTime: Infinity,
    meta: { handles: ["unavailable", "internal", "not_found", "forbidden"] },
  });
  const turn = live.data?.turn;
  const last = turn !== undefined && !isRunning(turn) ? turn : null;
  const isOver = last !== null || isGone(live.error);
  const { workspace_id, conversation_id, turn_id } = asked;
  useEffect(() => {
    if (!isOver) return;
    if (last !== null) putEnd(client, asked, last);
    onEnd(turn_id);
    void client.invalidateQueries({ queryKey: talkKeys.one(workspace_id, conversation_id) });
    void client.invalidateQueries({ queryKey: talkKeys.all(workspace_id) });
  }, [client, asked, isOver, last, onEnd, workspace_id, conversation_id, turn_id]);
}

/** Puts a question into its conversation as it ended, so that nobody sees it running until that is read again. */
function putEnd(client: QueryClient, { workspace_id, conversation_id }: Running, last: AiTurn) {
  client.setQueryData<InfiniteData<AiConversationTurns>>(
    talkKeys.one(workspace_id, conversation_id),
    (data) =>
      data && {
        ...data,
        pages: data.pages.map((page) => ({
          ...page,
          items: page.items.map((turn) => (turn.id === last.id ? last : turn)),
        })),
      },
  );
}

export const isRunning = ({ state }: AiTurn): boolean => state.state === "running";
