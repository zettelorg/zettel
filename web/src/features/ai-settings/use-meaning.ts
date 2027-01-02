import { useQuery, useQueryClient } from "@tanstack/react-query";

import { assistantSettingsKeys } from "@/api/assistant-settings-keys";
import { request } from "@/api/request";
import type { MeaningModelInput, MeaningOverview, MeaningTrialInput } from "@/api/types";
import { refusals, settle, useChange } from "@/features/settings";

/** How often the server is asked what comes of a trial, and how far the reading is. */
const TRIAL_MS = 1000;
const READING_MS = 5000;

function again(overview: MeaningOverview | undefined): number | false {
  if (overview === undefined) return false;
  if (overview.trial.state === "running" || overview.reading.state === "beginning") return TRIAL_MS;
  return overview.reading.state === "reading" || overview.trouble !== null ? READING_MS : false;
}

export function useMeaningOverview() {
  return useQuery({
    queryKey: assistantSettingsKeys.meaning,
    queryFn: ({ signal }) => request("GET /api/admin/meaning", {}, signal),
    refetchInterval: ({ state }) => again(state.data),
    // The page says in its own place that it could not be loaded.
    meta: { handles: "all" },
  });
}

/** Tries a model with made-up text. The overview says what comes of it. */
export function useTryModel() {
  const client = useQueryClient();
  return useChange({
    send: (body: MeaningTrialInput) => request("POST /api/admin/meaning/trial", { body }),
    notDone: ({ model }) => `“${model}” was not tried.`,
    known: () => refusals(["conflict", "Search by meaning is turned off on this server."]),
    done: (overview) => client.setQueryData(assistantSettingsKeys.meaning, overview),
    settled: (_overview, error) => settle(client, error, assistantSettingsKeys.meaning),
  });
}

/** Has the pages read by the model that was tried, or by the one of this server. `chosen` is called before the screen has it. */
export function useChooseModel(chosen: () => void = () => undefined) {
  const client = useQueryClient();
  return useChange({
    send: (body: MeaningModelInput) => request("PUT /api/admin/meaning", { body }),
    notDone: () => "The model was not changed.",
    known: () =>
      refusals([
        "conflict",
        "Another model was tried since, or the connection was changed. Try this one again.",
      ]),
    done: (overview) => {
      chosen();
      client.setQueryData(assistantSettingsKeys.meaning, overview);
      // Every workspace says where its text goes, and that is another place now.
      void client.invalidateQueries({
        predicate: ({ queryKey }) => queryKey[0] === "w" && queryKey[3] === "search",
      });
    },
    settled: (_overview, error) => settle(client, error, assistantSettingsKeys.meaning),
  });
}
