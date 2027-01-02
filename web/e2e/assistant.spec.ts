import { createServer, type Server } from "node:http";
import { text } from "node:stream/consumers";

import { expect, test, type Page } from "@playwright/test";

import { claim } from "./support/app.ts";
import { expectAccessible, expectAccessibleAtEverySize } from "./support/axe.ts";
import { join } from "./support/pages.ts";

/**
 * The assistant is set up: the admin of the server connects a provider, the workspace is switched on, and a
 * member agrees. The provider is a small one in this file, which the server reaches on the same machine.
 */

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };
const ben = { name: "Ben", email: "ben@example.org", password: "correct horse battery" };
const KEY = "sk-made-up-0123456789";
const MODEL = "made-up-large";

/** Everything that was sent to the provider, as one text. */
let sent = "";
let server: Server;

/** The events of an answer, as a provider that speaks like OpenAI writes them. */
function answer(body: string): string {
  const isTool = body.includes('"tools"');
  const call = { index: 0, id: "1", function: { name: "look_up", arguments: "{}" } };
  const password = /The password is (\w+)/.exec(body)?.[1] ?? "ready";
  const delta = isTool ? { tool_calls: [call] } : { content: password };
  const end = { delta: {}, finish_reason: isTool ? "tool_calls" : "stop" };
  const events = [{ delta }, end].map((choice) => JSON.stringify({ choices: [choice] }));
  return [...events, "[DONE]"].map((event) => `data: ${event}\n\n`).join("");
}

test.beforeAll(async () => {
  server = createServer((request, response) => {
    void text(request).then((body) => {
      sent += body;
      if (request.headers.authorization !== `Bearer ${KEY}`) {
        response.writeHead(401).end(JSON.stringify({ error: { message: "no such key" } }));
      } else if (request.method === "GET") {
        response.end(JSON.stringify({ data: [{ id: MODEL }, { id: "made-up-small" }] }));
      } else {
        response.setHeader("content-type", "text/event-stream").end(answer(body));
      }
    });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
});

test.afterAll(() => {
  server.close();
});

function address(): string {
  const at = server.address();
  if (at === null || typeof at === "string") throw new Error("the provider has no port");
  return `http://127.0.0.1:${at.port}/v1`;
}

const region = (page: Page, name: string) => page.getByRole("region", { name });

test("a provider is connected, switched on for a workspace, and agreed to", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  await page.goto("/admin/assistant");
  await page.getByRole("button", { name: "New connection" }).click();
  const form = page.getByRole("dialog", { name: "New connection" });
  await form.getByRole("combobox", { name: "Provider" }).click();
  await page.getByRole("option", { name: "Another one that speaks like OpenAI" }).click();
  await form.getByRole("textbox", { name: "Address" }).fill(address());
  await form.getByRole("textbox", { name: "Name" }).fill("At home");
  // Hidden as a password is, with a button for whoever wants to read what they typed.
  const key = form.getByLabel("Key", { exact: true });
  await expect(key).toHaveAttribute("type", "password");
  await expect(key).toHaveAttribute("autocomplete", "off");
  await key.fill(KEY);
  const show = form.getByRole("button", { name: "Show it" });
  await show.click();
  await expect(key).toHaveAttribute("type", "text");
  await expect(key).toHaveValue(KEY);
  await expectAccessible(page);
  await show.click();
  await expect(key).toHaveAttribute("type", "password");
  // A new connection is for no workspace until one is chosen.
  await expect(form.getByRole("combobox", { name: "Which workspaces may use it" })).toContainText(
    "Only those that I choose",
  );
  await form.getByRole("checkbox", { name: "Family" }).check();
  await form.getByRole("button", { name: "Add and check" }).click();

  // The list of models comes by itself, and one of them is tried.
  const home = region(page, "At home");
  await expect(home).toContainText("It answers, and has 2 models.");
  await expect(home).toContainText("Stored, ends in 6789");
  await home.getByRole("button", { name: "Choose models…" }).click();
  const models = page.getByRole("dialog", { name: "Models of At home" });
  await models.getByRole("checkbox", { name: MODEL }).check();
  await models.getByRole("button", { name: "Save" }).click();
  await expect(models).toBeHidden();
  await home.getByRole("button", { name: `Check ${MODEL}` }).click();
  await expect(home).toContainText(`${MODEL} answers, and can look things up.`);
  await expectAccessibleAtEverySize(page);
  expect(await page.content()).not.toContain(KEY);

  await page.goto("/w/family/settings/assistant");
  await page.getByRole("combobox", { name: "Model" }).click();
  await page.getByRole("option", { name: new RegExp(`^${MODEL}`) }).click();
  await page.getByRole("button", { name: "Switch on…" }).click();
  const question = page.getByRole("alertdialog");
  await expect(question.getByRole("list", { name: "It may read these spaces" })).toContainText(
    "General",
  );
  await expect(question.getByRole("list", { name: "These stay closed" })).toContainText("Private");
  await question.getByRole("button", { name: "Switch on" }).click();
  await expect(page.getByText("The assistant is on and uses")).toBeVisible();
  await expectAccessibleAtEverySize(page);

  // Ben is asked, and decides about his own space alone.
  const his = await join(page, browser, ben, "member");
  await his.goto("/w/family/settings/assistant");
  const agreement = region(his, "Your agreement");
  await expect(agreement).toContainText("Until you agree, nothing of yours goes there for that.");
  await agreement.getByRole("button", { name: "I agree" }).click();
  await expect(agreement.getByRole("button", { name: "Take it back" })).toBeVisible();
  await expect(his.getByRole("button", { name: "Close General" })).toBeHidden();
  await his.getByRole("button", { name: "Open Private" }).click();
  await his.getByRole("button", { name: "Open to the assistant" }).click();
  await expect(his.getByRole("button", { name: "Close Private" })).toBeVisible();

  // Of all this the provider has seen the made-up texts of the checks, and nobody's name.
  expect(sent).toContain("look_up");
  for (const word of ["Family", "General", "Ana", "Ben", "example.org"]) {
    expect(sent).not.toContain(word);
  }
});
