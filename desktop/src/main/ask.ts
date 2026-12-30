/**
 * The two requests that the app sends by itself: the question to an address whether it is a Zettel, and the
 * code of a sign-in that the browser of the system brought, for the server that made it. They go through
 * Chromium's network, so the proxy and the certificates of the system count for them as for a page. Neither
 * goes where the address sends a browser.
 *
 * The first one takes no cookie with it and keeps none. The second one goes out as from the server's own page:
 * with the cookies that the server has in the app, where it also puts the one of the new session.
 */
import { net, session, type ClientRequest, type IncomingMessage, type Session } from "electron";

import type { Answer, Ask, Question, ServerAddress } from "./server.ts";
import { CLAIM, type Claim } from "./sign-in/claim.ts";

/** Kept in memory only, and shared with no window. */
const PLACE = "check";

/**
 * Reads an answer up to the length that was asked for. One that is longer is told at once as an answer
 * without a text, and `stop` ends it: the rest is not waited for.
 */
function read(
  response: IncomingMessage,
  longest: number,
  done: (answer: Answer) => void,
  stop: () => void,
): void {
  const status = response.statusCode;
  const parts: Buffer[] = [];
  let size = 0;
  response.on("data", (part) => {
    if (size > longest) return;
    size += part.byteLength;
    if (size <= longest) {
      parts.push(part);
      return;
    }
    done({ kind: "answered", status, body: null });
    stop();
  });
  response.on("end", () => {
    if (size <= longest)
      done({ kind: "answered", status, body: Buffer.concat(parts).toString("utf8") });
  });
}

function send(
  request: ClientRequest,
  { longest, signal }: Omit<Question, "url">,
  body?: string,
): Promise<Answer> {
  return new Promise((resolve, reject) => {
    const stop = (): void => {
      request.abort();
      reject(new Error("no answer in time"));
    };
    signal.addEventListener("abort", stop, { once: true });
    const finish = (answer: Answer): void => {
      signal.removeEventListener("abort", stop);
      resolve(answer);
    };
    request.on("redirect", () => {
      request.abort();
      finish({ kind: "sent_on" });
    });
    request.on("response", (response) => {
      response.on("error", reject);
      response.on("aborted", () => {
        reject(new Error("the answer ended early"));
      });
      read(response, longest, finish, () => {
        request.abort();
      });
    });
    request.on("error", reject);
    request.end(body);
  });
}

export const ask: Ask = (question) => {
  const request = net.request({
    method: "GET",
    url: question.url,
    session: session.fromPartition(PLACE),
    credentials: "omit",
    useSessionCookies: false,
    redirect: "manual",
    cache: "no-store",
  });
  return send(request, question);
};

/** The answer to a code is one line. */
const LONGEST_END = 4 * 1024;

/** Brings a code to the server that made it. `place` is the session that its windows have. */
export function bring(
  place: Session,
  server: ServerAddress,
  claim: Claim,
  signal: AbortSignal,
): Promise<Answer> {
  if (signal.aborted) return Promise.reject(new Error("nobody waits any more"));
  const request = net.request({
    method: "POST",
    url: `${server.origin}${CLAIM}`,
    session: place,
    credentials: "include",
    // The server takes a change from its own pages alone. This is said by the app, and by no page.
    origin: server.origin,
    redirect: "manual",
    cache: "no-store",
  });
  request.setHeader("content-type", "application/json");
  return send(request, { longest: LONGEST_END, signal }, JSON.stringify(claim));
}
