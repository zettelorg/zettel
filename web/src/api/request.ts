import { partOf } from "@/lib/drafts";
import { fetched } from "@/lib/fetched-code";

import { createRequest, type RequestOptions } from "./client";
import { ApiError, DoneBefore } from "./errors";
import type { Ask } from "./found-again";
import { MAKES } from "./makes";
import { namedOnce, type Wish } from "./named-once";
import { AnswerLost } from "./outcome";
import type { RouteInput } from "./route";
import type { SeenRoutes } from "./seen";
import type { ApiRoutes } from "./types";

type Routes = SeenRoutes<ApiRoutes>;

export type RouteKey = keyof Routes;

/** What `request` takes for a route: exactly its parts that are not `null`. */
export type RequestInput<Route extends RouteKey> = RouteInput<Routes[Route]>;

/**
 * Asks the server: `await request("GET /api/session", {}, signal)`. It throws an `ApiError` for an
 * answer that is not 2xx. Pass a query's `signal`, so that a query nobody needs any more is
 * cancelled; leave it out for a write.
 *
 * Files are not for it: a browser loads one from its address, and `fetch` cannot tell how far an upload is.
 */
const send = createRequest<Routes>();

/** The requests that sign somebody in to this browser, or begin to. */
const signIns: ReadonlySet<RouteKey> = new Set<RouteKey>([
  "POST /api/auth/login",
  "POST /api/auth/sso/{provider}/start",
  "POST /api/auth/connect",
  "POST /api/auth/invites/accept",
  "POST /api/setup",
]);

/**
 * The server answers a sign-out by taking the browser's cookie away, whoever it belongs to by the
 * time the answer arrives. So the request ends with its page: kept alive, its answer could come
 * after somebody else has signed in, and sign them out.
 */
const endWithPage: ReadonlySet<RouteKey> = new Set<RouteKey>(["POST /api/auth/logout"]);

const makes: ReadonlySet<RouteKey> = new Set<RouteKey>(MAKES);

/**
 * A page without a title has nothing in it that anybody typed. Whoever asks for a new one wants a
 * new one, and not the one that got lost an hour ago and has been written in since.
 */
const isTyped = (body: unknown): boolean => partOf(body, "title") !== "";

/** Sends a request that signs somebody in, when and if it may be sent. */
type AroundSignIn = <Answer>(send: () => Promise<Answer>) => Promise<Answer>;

let aroundSignIn: AroundSignIn = (send) => send();

/**
 * Every request that signs somebody in is handed to `around`, which sends it when nothing of the
 * last person is on its way to the server any more, or not at all.
 */
export function holdSignIns(around: AroundSignIn): void {
  aroundSignIn = around;
}

const ask: Ask = (route, input) => send(route, input);

/**
 * What answers a change that was made before, for every route. No first page needs it: it is
 * fetched when a server first says so, which is after an answer got lost.
 */
const doneBefore = fetched(() => import("./done-before"));

/**
 * Sends a request once. If the server says that it has made the change before, for the same
 * request, this answers as the first time: see `done-before.ts`. Not where that may have been for
 * another wish in the same words: then it fails, and says that it was done before.
 */
const sendOnce = async <Route extends RouteKey>(
  route: Route,
  input: RequestInput<Route>,
  signal: AbortSignal | undefined,
  options: RequestOptions,
  wish: Wish = "the_same",
): Promise<Routes[Route]["response"]> => {
  try {
    return await send(route, input, signal, options);
  } catch (error) {
    if (!(error instanceof ApiError) || error.code !== "already_done") throw error;
    if (wish === "maybe_another") throw new DoneBefore(error, "news");
    const code = await doneBefore().catch(() => null);
    // The code did not arrive. The server has said that the change is done, and what it made: a
    // secret that nobody has seen is taken back by that, so its words are not replaced by fewer.
    if (code === null) throw error;
    const answer = await code.answerAgain(ask, route, input, error).catch(
      // The change is there, and nobody can say now what it looks like.
      (why: unknown) => new AnswerLost(why),
    );
    if (answer instanceof ApiError) throw answer;
    return answer;
  }
};

export const request: typeof send = (route, input, signal) => {
  const options = { endsWithPage: endWithPage.has(route) };
  const isMade = makes.has(route) && isTyped(partOf(input, "body"));
  const sending = () =>
    isMade
      ? namedOnce(JSON.stringify([route, input]), ({ changeKey, wish }) =>
          sendOnce(route, input, signal, { ...options, changeKey }, wish),
        )
      : sendOnce(route, input, signal, options);
  return signIns.has(route) ? aroundSignIn(sending) : sending();
};
