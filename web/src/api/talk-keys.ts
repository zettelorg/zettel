import type { AiConversationId, AiTurnId, WorkspaceId } from "./types";

/**
 * The query keys of a person's conversations with the assistant, below that of the workspace like
 * all others of it (`keys.ts`). They are apart from those because only the panel of the assistant
 * needs them, which is loaded when somebody opens it.
 */
export const talkKeys = {
  all: (w: WorkspaceId) => ["w", w, "assistant-talks"] as const,
  one: (w: WorkspaceId, c: AiConversationId) => ["w", w, "assistant-talk", c] as const,
  /** The question that is being answered. */
  turn: (w: WorkspaceId, c: AiConversationId, t: AiTurnId) =>
    ["w", w, "assistant-turn", c, t] as const,
};
