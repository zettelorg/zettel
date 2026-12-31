import type {
  AiBlock,
  AiConversation,
  AiPage,
  AiSource,
  AiStanding,
  AiTurn,
  AiTurnNow,
} from "@/api/types";
import { testId, testTime } from "@/test/ids";

const at = testTime("2026-12-28T10:00:00Z");

/** The workspace has the assistant, and the reader has agreed. */
export const ready: Extract<AiStanding, { state: "on" }> = {
  state: "on",
  model: "large",
  destination: { origin: "https://api.example.org", place: "outside" },
  agreement: { state: "given", at: at },
};

export function aTalk(n: number, title: string): AiConversation {
  return { id: testId("AiConversationId", n), title, created_at: at, used_at: at };
}

export const rent = {
  kind: "readable",
  id: testId("PageId", 7),
  title: "Rent",
  icon: null,
} as const satisfies AiPage;

export const source = (number: number, page: AiPage = rent): AiSource => ({
  number,
  page,
  from_earlier: false,
});

export const paragraph = (text: string, ...cites: number[]): AiBlock => ({
  indent: 0,
  content: {
    type: "paragraph",
    text: [
      { type: "text", text, marks: [] },
      ...cites.map((number) => ({ type: "cite", number }) as const),
    ],
  },
});

/** A question that is being answered, unless `changes` says something else. */
export function aTurn(n: number, changes: Partial<AiTurn> = {}): AiTurn {
  return {
    id: testId("AiTurnId", n),
    question: "When is the rent due?",
    answer: [],
    state: { state: "running" },
    standing: "kept",
    sources: [],
    looked_up: [],
    model: "large",
    started_at: at,
    ...changes,
  };
}

export const answered = (n: number, changes: Partial<AiTurn> = {}): AiTurn =>
  aTurn(n, {
    state: { state: "done" },
    answer: [paragraph("On the third.", 1)],
    sources: [source(1)],
    looked_up: [
      { at: "search", words: "rent due" },
      { at: "page", page: rent },
    ],
    ...changes,
  });

export const now = (turn: AiTurn, revision = 0): AiTurnNow => ({ turn, revision });
