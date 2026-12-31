import { createServer, type Server, type ServerResponse } from "node:http";
import { text } from "node:stream/consumers";

/**
 * A provider of language models on this machine that speaks chat completions, for the browser tests. No
 * model is behind it. Asked something with tools, it searches for it, reads the first page that was found, and
 * then says what the test has told it to.
 */
export interface Models {
  /** What an admin enters: `http://127.0.0.1:<port>/v1`. */
  address: string;
  /** Every request to answer something, as it came. */
  asked: string[];
  /** The last words of an answer. `[[s1]]` is the mark of the first page. */
  says: string;
  /** Writes half of the next answers, and the rest when it is opened. */
  hold: () => { open: () => void };
  close: () => void;
}

export const MODEL = "made-up-large";

interface Said {
  role: string;
  content: string | null;
}

const isSaid = (value: unknown): value is Said =>
  typeof value === "object" && value !== null && "role" in value && "content" in value;

/** What was said, in its order, out of the body of a request. */
function said(body: string): Said[] {
  const parsed: unknown = JSON.parse(body);
  if (typeof parsed !== "object" || parsed === null || !("messages" in parsed)) return [];
  return Array.isArray(parsed.messages) ? parsed.messages.filter(isSaid) : [];
}

const event = (choice: object) => `data: ${JSON.stringify({ choices: [choice] })}\n\n`;

function call(name: string, input: object): string {
  const wanted = { index: 0, id: "1", function: { name, arguments: JSON.stringify(input) } };
  return (
    event({ delta: { tool_calls: [wanted] } }) + event({ delta: {}, finish_reason: "tool_calls" })
  );
}

/** What it looks up next, or `null` when it answers. */
function lookup(messages: readonly Said[], hasTools: boolean): string | null {
  if (!hasTools) return null;
  const question = messages.findLastIndex(({ role }) => role === "user");
  const results = messages.slice(question).filter(({ role }) => role === "tool");
  if (results.length === 0) return call("search_pages", { words: messages[question]?.content });
  const first = /\[\[s(\d+)\]\]/.exec(results[0]?.content ?? "")?.[1];
  return results.length === 1 && first !== undefined
    ? call("read_page", { page: Number(first) })
    : null;
}

export async function startModels(): Promise<Models> {
  const waiting = new Set<() => void>();
  let isHeld = false;
  const answer = (response: ServerResponse, words: string) => {
    const half = Math.ceil(words.length / 2);
    const rest = () =>
      response.end(
        event({ delta: { content: words.slice(half) } }) +
          event({ delta: {}, finish_reason: "stop" }) +
          "data: [DONE]\n\n",
      );
    response.write(event({ delta: { content: words.slice(0, half) } }));
    if (isHeld) waiting.add(rest);
    else rest();
  };
  const server: Server = createServer((request, response) => {
    void text(request).then((body) => {
      if (request.method === "GET") {
        response.end(JSON.stringify({ data: [{ id: MODEL, context_length: 64_000 }] }));
        return;
      }
      models.asked.push(body);
      response.setHeader("content-type", "text/event-stream");
      const next = lookup(said(body), body.includes('"tools"'));
      if (next === null) answer(response, models.says);
      else response.end(next);
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const at = server.address();
  if (at === null || typeof at === "string") throw new Error("the provider has no port");
  const models: Models = {
    address: `http://127.0.0.1:${at.port}/v1`,
    asked: [],
    says: "On the third [[s1]].",
    hold: () => {
      isHeld = true;
      return {
        open: () => {
          isHeld = false;
          for (const rest of waiting) rest();
          waiting.clear();
        },
      };
    },
    close: () => {
      server.closeAllConnections();
      server.close();
    },
  };
  return models;
}
