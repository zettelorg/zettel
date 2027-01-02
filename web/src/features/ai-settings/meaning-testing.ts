import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import type { MeaningFit, MeaningModel, MeaningOverview, MeaningTrial } from "@/api/types";
import { mockApi, type MockHandlers } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { signedIn } from "@/test/people";
import { renderApp } from "@/test/render-app";

import { aConnection, anOverview, home } from "./testing";

export const OVERVIEW = "GET /api/admin/meaning";
export const TRY = "POST /api/admin/meaning/trial";
export const CHOOSE = "PUT /api/admin/meaning";

export const atHome = aConnection({ name: "At home", destination: home });

export const aMeaningModel = (changes: Partial<MeaningModel> = {}): MeaningModel => ({
  connection_id: testId("AiConnectionId", 1),
  connection_name: "At home",
  model: "bge-m3",
  destination: home,
  numbers: 1024,
  before_question: "",
  before_page: "",
  english_alone: false,
  ...changes,
});

export const builtIn = (changes: Partial<MeaningOverview> = {}): MeaningOverview => ({
  reading: { state: "ready" },
  model: null,
  trouble: null,
  others_allowed: true,
  trial: { state: "never" },
  ...changes,
});

export const found = {
  right: 24,
  answered: 31,
  wrong: 2,
  unanswered: 26,
  wrong_in_others: 1,
  unanswered_in_others: 14,
};

export const aFit = (changes: Partial<MeaningFit> = {}): MeaningFit => ({
  id: testId("MeaningTrialId", 5),
  model: aMeaningModel(),
  found,
  words: "known",
  minutes: 190,
  pages_compared: 14_000,
  compares_all: true,
  ...changes,
});

export const fit = (
  changes: Partial<MeaningFit> = {},
  fewer: MeaningFit | null = null,
): MeaningTrial => ({
  state: "fit",
  fit: aFit(changes),
  fewer,
  built_in_found: { ...found, right: 14, wrong: 0, wrong_in_others: 0 },
});

export function open(
  overview: MeaningOverview | (() => MeaningOverview),
  handlers: MockHandlers = {},
) {
  const api = mockApi({
    "GET /api/session": () => signedIn({ instance_role: "admin" }),
    "GET /api/admin/assistant": () => anOverview({ connections: [atHome] }),
    [OVERVIEW]: typeof overview === "function" ? overview : () => overview,
    ...handlers,
  });
  return { api, user: userEvent.setup(), ...renderApp("/admin/meaning") };
}

export const region = (name: string) => screen.findByRole("region", { name });
export const NOW = "Which model reads the pages";
export const ANOTHER = "Try another model";
