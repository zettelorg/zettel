import { queryOptions, useMutation, useQuery } from "@tanstack/react-query";

import { errorCode } from "@/api/errors";
import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { AppSignInAnswer, AppSignInQuestion } from "@/api/types";

import { AppAddress } from "./app-address";
import { leaveForApp } from "./leave";

/** The question that waits for an answer, found by a cookie. Asked once, as at `/connect`. */
const appQuestionQuery = queryOptions({
  queryKey: keys.appQuestion,
  queryFn: ({ signal }) => request("GET /api/auth/app", {}, signal),
  staleTime: Infinity,
  gcTime: 0,
  meta: { handles: "all" },
});

/**
 * Where the page stands. `closed`: nothing waits, because it was answered, took too long, or another
 * tab was asked something newer. `answered`: the browser is on its way to the app, whose own page
 * takes the place of this one. `lost`: the server named another place, and nothing was opened.
 */
export type AppAsked =
  | { state: "loading" }
  | { state: "waiting"; question: AppSignInQuestion }
  | { state: "closed" }
  | { state: "answered" }
  | { state: "lost" }
  | { state: "unknown"; error: unknown };

type Asked = Pick<ReturnType<typeof useQuery<AppSignInQuestion>>, "data" | "error" | "isPending">;

function standing({ data, error, isPending }: Asked): AppAsked {
  if (isPending) return { state: "loading" };
  if (data !== undefined) return { state: "waiting", question: data };
  return errorCode(error) === "not_found" ? { state: "closed" } : { state: "unknown", error };
}

/** The question of `/app-sign-in/question`, and what a yes and a no do. */
export function useAppQuestion() {
  const asked = useQuery(appQuestionQuery);
  const { mutate, ...answer } = useMutation({
    // Names the question on screen, so that a yes counts for no other.
    mutationFn: async (given: { id: AppSignInQuestion["id"]; answer: AppSignInAnswer }) => {
      const { url } = await request("POST /api/auth/app", { body: given });
      const to = AppAddress.read(url);
      if (to === null) return "lost";
      leaveForApp(to);
      return "answered";
    },
    meta: { handles: ["not_found"] },
  });
  const over: AppAsked | null =
    answer.data !== undefined
      ? { state: answer.data }
      : errorCode(answer.error) === "not_found"
        ? { state: "closed" }
        : null;
  return {
    asked: over ?? standing(asked),
    /** The answer that is on its way. */
    answering: answer.isPending ? answer.variables.answer : null,
    answer: mutate,
    asking: asked.isRefetching,
    askAgain: () => void asked.refetch(),
  };
}
