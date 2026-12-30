/**
 * What the app gives the server for a code that the browser brought, and what the server says to that. The
 * request goes out with the cookies of the server's own session in the app, and the answer puts the new one
 * there: no code of the app sees it.
 */
import type { Answer } from "../server.ts";

import { NOBODY_KNOWS, refusedFor, type End, type Purpose } from "./request.ts";

/** `claim_app_session` of the server. */
export const CLAIM = "/api/auth/app/session";

/** What is sent: what this was begun for, what the browser brought, and what only this app has. */
export interface Claim {
  readonly purpose: Purpose;
  readonly code: string;
  readonly verifier: string;
}

/** What the server says about how it ended. Whatever it says else, nobody is signed in by it. */
export function endOf(answer: Answer): End {
  if (answer.kind !== "answered" || answer.status !== 200 || answer.body === null) {
    return NOBODY_KNOWS;
  }
  let said: unknown;
  try {
    said = JSON.parse(answer.body);
  } catch {
    return NOBODY_KNOWS;
  }
  if (typeof said !== "object" || said === null || !("end" in said)) return NOBODY_KNOWS;
  switch (said.end) {
    case "signed_in":
      return { kind: "signed_in" };
    case "asked":
      return { kind: "asked" };
    case "refused":
      return "why" in said && typeof said.why === "string" ? refusedFor(said.why) : NOBODY_KNOWS;
    default:
      return NOBODY_KNOWS;
  }
}
