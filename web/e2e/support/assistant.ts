import { type APIRequestContext, type APIResponse, expect } from "@playwright/test";

import { at, read } from "./app.ts";

/** The version of the protocol that an AI client speaks, and says with every message. */
const VERSION = "2026-07-28";

/** An AI client, with what a person copied for it from the page: an address and a header. */
export interface Assistant {
  request: APIRequestContext;
  address: string;
  header: { name: string; value: string };
}

/** What a tool answered: `code` is `done`, or the code of the refusal. */
export interface Told {
  code: string;
  answer: unknown;
}

/**
 * Sends a message as an AI client does: one POST, and nothing that a browser would add. A call of a
 * tool names the tool in a header as well.
 */
export function send(
  assistant: Assistant,
  method: string,
  params: object,
  tool?: string,
): Promise<APIResponse> {
  const meta = {
    "io.modelcontextprotocol/protocolVersion": VERSION,
    "io.modelcontextprotocol/clientInfo": { name: "a browser test", version: "1" },
    "io.modelcontextprotocol/clientCapabilities": {},
  };
  return assistant.request.post(assistant.address, {
    headers: {
      [assistant.header.name]: assistant.header.value,
      accept: "application/json, text/event-stream",
      "mcp-protocol-version": VERSION,
      "mcp-method": method,
      ...(tool !== undefined && { "mcp-name": tool }),
    },
    data: { jsonrpc: "2.0", id: 1, method, params: { ...params, _meta: meta } },
  });
}

/** Calls a tool. */
export async function tell(assistant: Assistant, name: string, input: object): Promise<Told> {
  const response = await send(assistant, "tools/call", { name, arguments: input }, name);
  expect(response.status(), await response.text()).toBe(200);
  const body: unknown = await response.json();
  const result = at(body, "result");
  const answer = at(result, "structuredContent");
  return { code: at(result, "isError") === true ? read(answer, "code") : "done", answer };
}

/**
 * The same as a model does it that has read nothing before: a change needs the line that says what it
 * does, and the first answer says which line is right.
 */
export async function insist(assistant: Assistant, name: string, input: object): Promise<Told> {
  const first = await tell(assistant, name, input);
  if (first.code !== "destination_changed") return first;
  const field = read(first.answer, "field");
  return tell(assistant, name, { ...input, [field]: read(first.answer, field) });
}

/** What the server says about the token that an assistant has: its name and what it may do. */
export async function tokenOf(assistant: Assistant): Promise<{ name: string; scope: string }> {
  const answer = await assistant.request.get("/api/token", {
    headers: { [assistant.header.name]: assistant.header.value },
  });
  expect(answer.status(), await answer.text()).toBe(200);
  const body: unknown = await answer.json();
  return { name: read(body, "token", "name"), scope: read(body, "token", "scope") };
}
