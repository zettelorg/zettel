import {
  type APIRequestContext,
  type APIResponse,
  expect,
  type Locator,
  type Page,
  test,
} from "@playwright/test";

import { at, call, claim, ORIGIN, read, workspaceId } from "./support/app.ts";
import { expectAccessibleAtEverySize } from "./support/axe.ts";
import { makePage, ownSpace, teamSpace } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

const W = "/api/workspaces/{workspace_id}";
const TOKENS = "/w/family/settings/tokens";
const NAME = "Claude Code on the laptop";

/** The version of the protocol that an AI client speaks, and says with every message. */
const VERSION = "2026-07-28";

/** An AI client, with what a person copied for it from the page: an address and a header. */
interface Assistant {
  request: APIRequestContext;
  address: string;
  header: { name: string; value: string };
}

/** What a tool answered: `code` is `done`, or the code of the refusal. */
interface Told {
  code: string;
  answer: unknown;
}

/**
 * Sends a message as an AI client does: one POST, and nothing that a browser would add. A call of a
 * tool names the tool in a header as well.
 */
function send(
  assistant: Assistant,
  method: string,
  params: object,
  tool?: string,
): Promise<APIResponse> {
  const meta = {
    "io.modelcontextprotocol/protocolVersion": VERSION,
    "io.modelcontextprotocol/clientInfo": { name: "connect.spec", version: "1" },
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
async function tell(assistant: Assistant, name: string, input: object): Promise<Told> {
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
async function insist(assistant: Assistant, name: string, input: object): Promise<Told> {
  const first = await tell(assistant, name, input);
  if (first.code !== "destination_changed") return first;
  const field = read(first.answer, "field");
  return tell(assistant, name, { ...input, [field]: read(first.answer, field) });
}

/** Presses the button that copies a line, and answers with what is on the clipboard then. */
async function copy(page: Page, from: Locator, line: string, begins: string): Promise<string> {
  await from.getByRole("button", { name: `Copy ${line}`, exact: true }).click();
  const clipboard = async () => String(await page.evaluate("navigator.clipboard.readText()"));
  await expect.poll(clipboard).toContain(begins);
  return clipboard();
}

/** Run in the page, as text: what each field of the open dialog holds, read at one moment. */
const valuesOfFields = `[...document.querySelectorAll('[role="dialog"] input')].map((field) => field.value)`;

/** What the fields of the open dialog hold, for those that have `text` in them. */
async function fieldsWith(page: Page, text: string): Promise<string[]> {
  const values: unknown = await page.evaluate(valuesOfFields);
  const all: unknown[] = Array.isArray(values) ? values : [];
  expect(all.length, "fields in the dialog").toBeGreaterThan(1);
  return all.map(String).filter((value) => value.includes(text));
}

/** What the browser keeps of a visit besides the page itself. Run in the page, as text. */
const keptByTheBrowser =
  "JSON.stringify([history.state, { ...localStorage }, { ...sessionStorage }])";
const kept = async (page: Page) => String(await page.evaluate(keptByTheBrowser));

test("Ana connects an AI client with a token for one space, and sees what it did", async ({
  page,
  playwright,
}) => {
  test.setTimeout(120_000);
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await claim(page, ana, "Family");
  const workspace_id = await workspaceId(page, "family");
  const general = await teamSpace(page, "General");
  const recipes = await makePage(page, "Recipes", { in: "space", space_id: general });
  const archive = await makePage(page, "Archive", { in: "space", space_id: general });
  const soup = await makePage(page, "Soup", { in: "page", page_id: recipes });

  // A token for one space, with the form saying who reads there.
  await page.goto(TOKENS);
  await expect(page.getByText("Nothing yet")).toBeVisible();
  await page.getByRole("button", { name: "New token" }).click();
  const form = page.getByRole("dialog", { name: "New token" });
  await form.getByLabel("Name").fill(NAME);
  await form.getByRole("combobox", { name: "What it may do" }).click();
  await page.getByRole("option", { name: "Read and write" }).click();
  await form.getByRole("combobox", { name: "Where may it go?" }).click();
  await page.getByRole("option", { name: "General · read by you alone" }).click();
  // Nothing about AI assistants to agree to: in one space they write as the token does.
  await expect(form.getByRole("checkbox")).toHaveCount(0);
  await form.getByRole("button", { name: "Create token" }).click();

  // The token, once, and next to it how to connect a program: with ztl first.
  const shown = page.getByRole("dialog", { name: "Copy your new token" });
  const guide = shown.getByRole("region", { name: "Connect a program" });
  await expect(guide.getByRole("textbox", { name: "Sign ztl in", exact: true })).toHaveValue(
    `ztl login --server ${ORIGIN} --workspace family`,
  );
  await expect(guide.getByRole("textbox", { name: "Claude Code", exact: true })).toHaveValue(
    "claude mcp add zettel -- ztl mcp --tools all",
  );
  const token = await shown.getByRole("textbox", { name: "Token", exact: true }).inputValue();
  expect(token).toMatch(/^ztl_pat_/);
  expect(await fieldsWith(page, token)).toEqual([token]);

  // For a service on the internet: this server is at http://localhost, which Claude cannot reach.
  await guide.getByRole("tab", { name: "A service on the internet" }).click();
  await expect(guide.getByRole("note").filter({ hasText: "Anthropic" })).toContainText(
    `They cannot reach ${ORIGIN}: its address has no HTTPS. A program on this computer can, through ztl.`,
  );
  await expect(guide.getByRole("textbox", { name: "Header", exact: true })).toHaveValue(
    "Authorization: Bearer ztl_pat_…",
  );
  // The token is in the one field that is for copying it, and in nothing else of the page.
  expect(await fieldsWith(page, token)).toEqual([token]);
  expect(await shown.innerText()).not.toContain(token);
  expect(page.url()).not.toContain(token);
  expect(await kept(page)).not.toContain(token);
  await expectAccessibleAtEverySize(page);

  // What a person copies for the program: the address, and the header with the token in it.
  const address = await copy(page, guide, "Address, for Claude", ORIGIN);
  expect(address).toBe(`${ORIGIN}/api/mcp?tools=all`);
  const header = await copy(page, guide, "Header", "Authorization");
  expect(header).toBe(`Authorization: Bearer ${token}`);
  // Copied on purpose, and still not on the screen.
  await expect(guide.getByRole("textbox", { name: "Header", exact: true })).toHaveValue(
    "Authorization: Bearer ztl_pat_…",
  );
  const [name = "", value = ""] = header.split(": ");
  const assistant: Assistant = {
    request: await playwright.request.newContext(),
    address,
    header: { name, value },
  };

  // The program makes a page, moves one, and tries to take one out of the space.
  const order = { to: "last" };
  const made = await insist(assistant, "create_page", {
    parent: { in: "space", space_id: general },
    order,
    title: "Shopping list",
    icon: null,
  });
  expect(made.code, JSON.stringify(made.answer)).toBe("done");
  const moved = await insist(assistant, "move_page", {
    page_id: soup,
    parent: { in: "page", page_id: archive },
    order,
  });
  expect(moved.code, JSON.stringify(moved.answer)).toBe("done");
  const out = await insist(assistant, "move_page", {
    page_id: soup,
    parent: { in: "space", space_id: await ownSpace(page) },
    order,
  });
  expect(out.code).toBe("not_found");
  // What became of each is written down after the answer.
  await expect
    .poll(async () => {
      const { body } = await call(page, `GET ${W}/token-activity`, { path: { workspace_id } });
      const entries = at(body, "entries");
      const all: unknown[] = Array.isArray(entries) ? entries : [];
      return all.map((entry) => read(entry, "outcome", "kind"));
    })
    .toEqual(["refused", "done", "done"]);

  await shown.getByRole("button", { name: "I have copied it" }).click();
  await expect(shown).toBeHidden();
  expect(await page.content()).not.toContain(token);
  expect(await kept(page)).not.toContain(token);

  // What the token did, the newest first, in sentences.
  await page.reload();
  expect(await page.content()).not.toContain(token);
  const list = page.getByRole("table", { name: "Your API tokens for Family" });
  await expect(list.getByRole("row", { name: NAME })).toContainText("General");
  const did = page.getByRole("table", { name: "What your tokens did" }).getByRole("row");
  await expect(did).toHaveCount(4);
  await expect(did.nth(1)).toContainText(`${NAME} tried to move the page “Soup”, as an AI client.`);
  await expect(did.nth(1)).toContainText(
    "It was not done: what it was about was gone, or out of the token's reach.",
  );
  await expect(did.nth(1).getByRole("button")).toHaveCount(0);
  await expect(did.nth(2)).toContainText(`${NAME} moved the page “Soup”, as an AI client.`);
  await expect(did.nth(2)).toContainText("It was in “Recipes” before.");
  await expect(did.nth(3)).toContainText(`${NAME} made the page “Shopping list”, as an AI client.`);
  await expect(did.nth(3)).toContainText("To undo it, put the page in the trash.");
  await expectAccessibleAtEverySize(page);

  // The move is put back from here.
  await did.nth(2).getByRole("button", { name: "Move back “Soup”" }).click();
  await expect(did.nth(2)).toContainText("It was in “Recipes” before, and is back there now.");
  await expect(did.nth(2).getByRole("button")).toHaveCount(0);
  const now = await call(page, `GET ${W}/pages/{page_id}`, {
    path: { workspace_id, page_id: soup },
  });
  expect(read(now.body, "node", "placement", "parent_id")).toBe(recipes);

  // The lines again, for a token that was made before: without the token.
  await page.getByRole("button", { name: `Actions for ${NAME}` }).click();
  await page.getByRole("menuitem", { name: "Connect a program…" }).click();
  const again = page.getByRole("dialog", { name: `Connect a program with “${NAME}”` });
  await expect(again.getByRole("textbox", { name: "Sign ztl in", exact: true })).toHaveValue(
    `ztl login --server ${ORIGIN} --workspace family`,
  );
  await again.getByRole("tab", { name: "A service on the internet" }).click();
  expect(await copy(page, again, "Header", "Authorization")).toBe(
    "Authorization: Bearer ztl_pat_…",
  );

  // Revoked, the program is shut out at once.
  await again.getByRole("button", { name: "Done" }).click();
  await page.getByRole("button", { name: `Actions for ${NAME}` }).click();
  await page.getByRole("menuitem", { name: "Revoke…" }).click();
  await page.getByRole("alertdialog").getByRole("button", { name: "Revoke token" }).click();
  await expect(list).toBeHidden();
  expect((await send(assistant, "tools/list", {})).status()).toBe(401);
});
