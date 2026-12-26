import { expect, type Locator, type Page, test } from "@playwright/test";

import { at, call, claim, ORIGIN, read, workspaceId } from "./support/app.ts";
import { type Assistant, insist, send, tell, tokenOf } from "./support/assistant.ts";
import { expectAccessibleAtEverySize } from "./support/axe.ts";
import { makePage, ownSpace, teamSpace } from "./support/pages.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

const W = "/api/workspaces/{workspace_id}";
const TOKENS = "/w/family/settings/tokens";
/** Two programs, each with a token of its own. */
const CLAUDE = "Claude Code on the laptop";
const CODEX = "Codex, to read";
const MASKED = "ztl_pat_…";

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

/** Chooses from a list that opens below its field. */
async function choose(page: Page, within: Locator, field: string, option: string): Promise<void> {
  await within.getByRole("combobox", { name: field }).click();
  await page.getByRole("option", { name: option, exact: true }).click();
}

const whichProgram = "Which program do you want to connect?";
const field = (within: Locator, name: string) => within.getByRole("textbox", { name, exact: true });

interface Wanted {
  name: string;
  scope: string;
  where: string;
}

/** Makes a token through the form, and answers with the dialog that shows it once. */
async function makeToken(page: Page, { name, scope, where }: Wanted): Promise<Locator> {
  await page.getByRole("button", { name: "New token" }).click();
  const form = page.getByRole("dialog", { name: "New token" });
  await form.getByLabel("Name").fill(name);
  await choose(page, form, "What it may do", scope);
  await choose(page, form, "Where may it go?", where);
  await form.getByRole("button", { name: "Create token" }).click();
  const shown = page.getByRole("dialog", { name: "Copy your new token" });
  await expect(field(shown, "Token")).toHaveValue(/^ztl_pat_/);
  return shown;
}

/** The token is in the one field that is for copying it, and in nothing else of the page. */
async function expectKeptToItself(page: Page, shown: Locator, token: string): Promise<void> {
  expect(await fieldsWith(page, token)).toEqual([token]);
  expect(await shown.innerText()).not.toContain(token);
  expect(page.url()).not.toContain(token);
  expect(await kept(page)).not.toContain(token);
}

/** The words after a flag in a line that was copied, or the one in the quotes after it. */
function after(line: string, flag: string): string {
  const [, quoted, plain] = new RegExp(`${flag} (?:"([^"]*)"|(\\S+))`).exec(line) ?? [];
  const found = quoted ?? plain;
  if (found === undefined) throw new Error(`no ${flag} in ${line}`);
  return found;
}

test("Ana connects two programs, one after the other, and sees what each did and tried", async ({
  page,
  playwright,
}) => {
  test.setTimeout(180_000);
  await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await claim(page, ana, "Family");
  const workspace_id = await workspaceId(page, "family");
  const general = await teamSpace(page, "General");
  const recipes = await makePage(page, "Recipes", { in: "space", space_id: general });
  const archive = await makePage(page, "Archive", { in: "space", space_id: general });
  const soup = await makePage(page, "Soup", { in: "page", page_id: recipes });
  const request = await playwright.request.newContext({ baseURL: ORIGIN });

  // ── The first program: Claude Code, with a token for one space ──────────────────────────────────
  await page.goto(TOKENS);
  await expect(page.getByText("Nothing yet")).toBeVisible();
  let shown = await makeToken(page, {
    name: CLAUDE,
    scope: "Read and write",
    where: "General · read by you alone",
  });
  let guide = shown.getByRole("region", { name: "Connect a program" });
  const first = await field(shown, "Token").inputValue();
  // Which program is asked first, and nothing is shown before that.
  await expect(guide.getByRole("listitem")).toHaveCount(0);
  await choose(page, guide, whichProgram, "Claude Code");
  await expectKeptToItself(page, shown, first);
  await expectAccessibleAtEverySize(page);

  // One command, which a person can run as it is. It shows a stand-in and copies the token.
  const short = guide.getByRole("region", { name: "With one command" });
  await expect(field(short, "Add Zettel to Claude Code")).toHaveValue(new RegExp(`${MASKED}"$`));
  const command = await copy(page, short, "Add Zettel to Claude Code", "claude mcp add");
  await expectKeptToItself(page, shown, first);
  expect(command).toContain("--transport http --scope user ");
  const [, firstServer = ""] = /--scope user (\S+) "/.exec(command) ?? [];
  const [header = "", value = ""] = after(command, "--header").split(": ");
  expect(value).toBe(`Bearer ${first}`);
  const claude: Assistant = {
    request,
    address: `${ORIGIN}/api/mcp?tools=all`,
    header: { name: header, value },
  };
  expect(command).toContain(` "${claude.address}" `);
  // The way through ztl has a profile for this token alone, the same in both of its lines.
  const through = guide.getByRole("region", { name: /^With ztl/ });
  const login = await field(through, "Sign ztl in").inputValue();
  const firstProfile = after(login, "--profile");
  expect(login).toBe(`ztl login --profile ${firstProfile} --server "${ORIGIN}" --workspace family`);
  await expect(field(through, "Add Zettel to Claude Code")).toHaveValue(
    `claude mcp add --scope user ${firstServer} -- ztl mcp --profile ${firstProfile} --tools all`,
  );
  expect(firstServer).toBe(`zettel-${firstProfile}`);
  expect(firstProfile).toMatch(/^claude-code-on-the-laptop-[a-z0-9]+$/);

  // claude.ai connects from the internet, and this server is at http://localhost.
  await choose(page, guide, whichProgram, "claude.ai");
  await expect(guide.getByRole("note")).toContainText(
    `They cannot reach ${ORIGIN}: its address has no HTTPS.`,
  );
  await expect(guide.getByRole("listitem")).toHaveCount(0);
  await guide.getByRole("button", { name: "Show Claude Code instead" }).click();
  await expect(guide.getByRole("combobox", { name: whichProgram })).toBeFocused();

  // The program makes a page, moves one, and tries to take one out of its space.
  const order = { to: "last" };
  const made = await insist(claude, "create_page", {
    parent: { in: "space", space_id: general },
    order,
    title: "Shopping list",
    icon: null,
  });
  expect(made.code, JSON.stringify(made.answer)).toBe("done");
  const moved = await insist(claude, "move_page", {
    page_id: soup,
    parent: { in: "page", page_id: archive },
    order,
  });
  expect(moved.code, JSON.stringify(moved.answer)).toBe("done");
  const out = await insist(claude, "move_page", {
    page_id: soup,
    parent: { in: "space", space_id: await ownSpace(page) },
    order,
  });
  expect(out.code).toBe("not_found");
  await shown.getByRole("button", { name: "I have copied it" }).click();
  await expect(shown).toBeHidden();
  expect(await page.content()).not.toContain(first);
  expect(await kept(page)).not.toContain(first);

  // ── The second program: Codex, with a token that only reads, everywhere ─────────────────────────
  shown = await makeToken(page, { name: CODEX, scope: "Read only", where: "The whole workspace" });
  guide = shown.getByRole("region", { name: "Connect a program" });
  const second = await field(shown, "Token").inputValue();
  expect(second).not.toBe(first);
  await choose(page, guide, whichProgram, "Codex");
  const plain = guide.getByRole("region", { name: "With an address and a variable" });
  const added = await copy(page, plain, "Add Zettel to Codex", "codex mcp add");
  const exported = await copy(page, plain, "The variable with the token", "export ");
  await expectKeptToItself(page, shown, second);
  const variable = after(added, "--bearer-token-env-var");
  expect(exported).toBe(`export ${variable}="${second}"`);
  const codex: Assistant = {
    request,
    address: after(added, "--url"),
    header: { name: "Authorization", value: `Bearer ${second}` },
  };
  expect(codex.address).toBe(`${ORIGIN}/api/mcp`);
  // Nothing of the second program is called what the first one's is.
  const [, secondServer = ""] = /^codex mcp add (\S+) /.exec(added) ?? [];
  const secondProfile = after(
    await field(guide.getByRole("region", { name: /^With ztl/ }), "Sign ztl in").inputValue(),
    "--profile",
  );
  expect(secondServer).toBe(`zettel-${secondProfile}`);
  expect(secondProfile).toMatch(/^codex-to-read-[a-z0-9]+$/);
  expect([secondServer, secondProfile, variable]).not.toContain(firstServer);
  expect(secondProfile).not.toBe(firstProfile);
  await shown.getByRole("button", { name: "I have copied it" }).click();
  await expect(shown).toBeHidden();

  // It reads, and what it may not do it tries in vain: twice.
  expect((await tell(codex, "list_spaces", {})).code).toBe("done");
  const rename = { page_id: soup, body: { edit: "set_title", title: "Mine now" } };
  for (const _attempt of [1, 2])
    expect((await tell(codex, "change_page", rename)).code).toBe("forbidden");

  // The first program goes on with its own token and what that may do, not with the second one's.
  expect(await tokenOf(claude)).toEqual({ name: CLAUDE, scope: "write" });
  expect(await tokenOf(codex)).toEqual({ name: CODEX, scope: "read" });
  const renamed = await insist(claude, "change_page", {
    page_id: recipes,
    body: { edit: "set_title", title: "Recipes of the family" },
  });
  expect(renamed.code, JSON.stringify(renamed.answer)).toBe("done");

  // What became of each is written down after the answer.
  await expect
    .poll(async () => {
      const { body } = await call(page, `GET ${W}/token-activity`, { path: { workspace_id } });
      const entries = at(body, "entries");
      const all: unknown[] = Array.isArray(entries) ? entries : [];
      return all.map(
        (entry) => `${read(entry, "outcome", "kind")} ${String(at(entry, "attempts"))}`,
      );
    })
    .toEqual(["done 1", "refused 2", "refused 1", "done 1", "done 1"]);

  // ── What the tokens did, the newest first, in sentences ─────────────────────────────────────────
  await page.reload();
  for (const token of [first, second]) expect(await page.content()).not.toContain(token);
  const list = page.getByRole("table", { name: "Your API tokens for Family" });
  await expect(list.getByRole("row", { name: CLAUDE })).toContainText("General");
  const did = page.getByRole("table", { name: "What your tokens did" }).getByRole("row");
  await expect(did).toHaveCount(6);
  await expect(did.nth(1)).toContainText(
    `${CLAUDE} changed the title or the icon of the page “Recipes of the family”, as an AI client.`,
  );
  await expect(did.nth(2)).toContainText(
    `${CODEX} tried to change the title or the icon of the page “Soup”, as an AI client.`,
  );
  await expect(did.nth(2)).toContainText(
    "It was not done: the token, or your own role, does not allow it.",
  );
  await expect(did.nth(2)).toContainText("It tried this 2 times within an hour.");
  await expect(did.nth(3)).toContainText(
    `${CLAUDE} tried to move the page “Soup”, as an AI client.`,
  );
  await expect(did.nth(3)).toContainText(
    "It was not done: what it was about was gone, or out of the token's reach.",
  );
  await expect(did.nth(3).getByRole("button")).toHaveCount(0);
  await expect(did.nth(4)).toContainText(`${CLAUDE} moved the page “Soup”, as an AI client.`);
  await expect(did.nth(4)).toContainText("It was in “Recipes of the family” before.");
  await expect(did.nth(5)).toContainText(
    `${CLAUDE} made the page “Shopping list”, as an AI client.`,
  );
  await expect(did.nth(5)).toContainText("To undo it, put the page in the trash.");
  await expectAccessibleAtEverySize(page);

  // The move is put back from here.
  await did.nth(4).getByRole("button", { name: "Move back “Soup”" }).click();
  await expect(did.nth(4)).toContainText(
    "It was in “Recipes of the family” before, and is back there now.",
  );
  await expect(did.nth(4).getByRole("button")).toHaveCount(0);
  // The list says it at once, as the tree does, and the server has it a moment later.
  const where = { workspace_id, page_id: soup };
  await expect
    .poll(async () => {
      const { body } = await call(page, `GET ${W}/pages/{page_id}`, { path: where });
      return read(body, "node", "placement", "parent_id");
    })
    .toBe(recipes);

  // The lines again, for a token that was made before: the same names, and no token.
  await page.getByRole("button", { name: `Actions for ${CLAUDE}` }).click();
  await page.getByRole("menuitem", { name: "Connect a program…" }).click();
  const again = page.getByRole("dialog", { name: `Connect a program with “${CLAUDE}”` });
  await choose(page, again, whichProgram, "Claude Code");
  await expect(field(again, "Sign ztl in")).toHaveValue(login);
  const later = await copy(
    page,
    again.getByRole("region", { name: "With one command" }),
    "Add Zettel to Claude Code",
    "claude mcp add",
  );
  expect(later).toBe(command.replace(first, MASKED));

  // Revoked, the first program is shut out at once, and the second one is not.
  await again.getByRole("button", { name: "Done" }).click();
  await page.getByRole("button", { name: `Actions for ${CLAUDE}` }).click();
  await page.getByRole("menuitem", { name: "Revoke…" }).click();
  const asked = page.getByRole("alertdialog");
  await asked.getByRole("button", { name: "Revoke token" }).click();
  // The question goes when the server has answered. Behind it the rows count as hidden anyway.
  await expect(asked).toBeHidden();
  await expect(list.getByRole("row", { name: CLAUDE })).toHaveCount(0);
  await expect(list.getByRole("row", { name: CODEX })).toBeVisible();
  expect((await send(claude, "tools/list", {})).status()).toBe(401);
  expect((await tell(codex, "list_spaces", {})).code).toBe("done");
});
