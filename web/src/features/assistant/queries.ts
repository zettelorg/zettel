import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";

import { itemsOf, joined, nextPart } from "@/api/list";
import { request } from "@/api/request";
import { talkKeys } from "@/api/talk-keys";
import type { AiConversationId, AiTurn, AiTurnId, AiTurnNow, WorkspaceId } from "@/api/types";
import { useWorkspace } from "@/app/session";

export const TALKS = "/api/workspaces/{workspace_id}/assistant/conversations";
export const TALK = `${TALKS}/{conversation_id}` as const;
export const TURN = `${TALK}/turns/{turn_id}` as const;

/** The conversations of the reader, the one that was used last first. */
export function useTalks() {
  const { id } = useWorkspace();
  return useQuery({
    queryKey: talkKeys.all(id),
    queryFn: ({ signal }) =>
      itemsOf(request(`GET ${TALKS}`, { path: { workspace_id: id } }, signal)),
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

/** A question that is being answered. */
export interface Running {
  workspace_id: WorkspaceId;
  conversation_id: AiConversationId;
  turn_id: AiTurnId;
}

/**
 * The question as far as its answer has come, asked for again and again until it has ended: each
 * time with the state that was seen last, so the answer comes when there is something new. A tab in
 * the background goes on asking, because the server stops a question that nobody asks about.
 * `null` asks for nothing.
 */
export function useLiveTurn(asked: Running | null) {
  const client = useQueryClient();
  const key =
    asked === null
      ? NOTHING
      : talkKeys.turn(asked.workspace_id, asked.conversation_id, asked.turn_id);
  return useQuery({
    queryKey: key,
    enabled: asked !== null,
    queryFn: ({ signal }) => {
      if (asked === null) throw new Error("no question is being answered");
      const seen = client.getQueryData<AiTurnNow>(key)?.revision ?? null;
      return request(`GET ${TURN}`, { path: asked, query: { seen } }, signal);
    },
    refetchInterval: ({ state }) => {
      if (state.data !== undefined && !isRunning(state.data.turn)) return false;
      return state.status === "error" || state.fetchFailureCount > 0 ? LATER_MS : AT_ONCE_MS;
    },
    refetchIntervalInBackground: true,
    staleTime: Infinity,
    gcTime: 0,
    meta: { handles: ["unavailable", "internal", "not_found"] },
  });
}

export const isRunning = ({ state }: AiTurn): boolean => state.state === "running";
