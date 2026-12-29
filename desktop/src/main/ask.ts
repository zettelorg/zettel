/**
 * The one request that the app sends by itself: the question to an address whether it is a Zettel. It goes
 * through Chromium's network, so the proxy and the certificates of the system count for it as for a page. It
 * takes no cookie with it and keeps none, and it does not go where the address sends a browser.
 */
import { net, session, type ClientRequest, type IncomingMessage } from "electron";

import type { Answer, Ask, Question } from "./server.ts";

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

function send(request: ClientRequest, { longest, signal }: Question): Promise<Answer> {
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
    request.end();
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
