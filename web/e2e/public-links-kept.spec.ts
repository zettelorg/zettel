import { expect, test } from "@playwright/test";

import { call, claim, expectFits, pathOf, read, signIn } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import { heading, makePage, pageAddress, row, teamSpace } from "./support/pages.ts";
import {
  badge,
  GONE,
  inside,
  kept,
  link,
  linkAction,
  linkRow,
  makeLink,
  newLink,
  P,
  path,
  publicPart,
  shownAddress,
  title,
  visitor,
  write,
} from "./public-links-page.ts";

// The server of this file has a secret key (public-links-kept.env), so it seals every address that it keeps.

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

/** What the tests learn on the way and need later. They run in order, on one server. */
const known = { plan: "", budget: "", press: "", team: "" };

const ADDRESS = /^http:\/\/localhost:8080\/shared\/[^/]+$/;

test("1. a page gets two links that show different things, and neither address stays in the browser", async ({
  page,
  browser,
}) => {
  await claim(page, ana, "Family");
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  known.plan = await makePage(page, "Plan", general);
  known.budget = await makePage(page, "Budget", { in: "page", page_id: known.plan });
  await write(page, known.budget, "Trains cost 240.");
  await page.goto(pageAddress(known.plan));
  await expect(heading(page, "Plan")).toBeVisible();
  const part = await publicPart(page, "Plan");

  // The first one shows the page alone.
  await newLink(part).click();
  const form = page.getByRole("dialog", { name: "New public link" });
  await form.getByRole("textbox", { name: "Name" }).fill("Press");
  await form.getByRole("combobox", { name: "Shows" }).click();
  await page.getByRole("option", { name: "Only this page" }).click();
  await expectAccessible(page);
  await form.getByRole("button", { name: "Make link" }).click();
  const shown = shownAddress(page);
  const field = shown.getByRole("textbox", { name: "Address" });
  await expect(field).toHaveValue(ADDRESS);
  known.press = pathOf(await field.inputValue());
  await expect(shown).toContainText("You can copy it again from the list of links");
  await expectAccessible(page);
  // It can be had again, so Escape closes it and nothing is asked.
  await page.keyboard.press("Escape");
  await expect(shown).toBeHidden();
  await expect(linkRow(part, "Press")).toBeVisible();

  // The second one shows the pages below as well.
  await makeLink(page, part, "Team");
  await expect(field).toHaveValue(ADDRESS);
  known.team = pathOf(await field.inputValue());
  expect(known.team).not.toBe(known.press);
  await shown.getByRole("button", { name: "Done" }).click();
  await expect(shown).toBeHidden();

  // The newest first, each with what it shows, and nothing of an address.
  await expect(part.getByRole("listitem")).toHaveCount(2);
  await expect(part.getByRole("listitem").first()).toContainText("Team");
  await expect(linkRow(part, "Press")).toContainText("Shows only this page.");
  await expect(linkRow(part, "Team")).toContainText("Shows this page and the pages below it.");
  await expect(linkRow(part, "Press")).toContainText("Never opened.");
  for (const address of [known.press, known.team]) {
    const secret = address.split("/").at(-1) ?? "";
    expect(secret.length).toBeGreaterThan(30);
    expect(await page.content()).not.toContain(secret);
    expect(await page.evaluate(kept)).not.toContain(secret);
  }
  await expectAccessible(page);

  // Whoever has the first cannot read what only the second shows.
  const visit = await visitor(browser);
  await visit.page.goto(known.press);
  await expect(title(visit.page, "Plan")).toBeVisible();
  await expect(inside(visit.page)).toHaveCount(0);
  await visit.page.goto(`${known.press}/${known.budget}`);
  await expect(title(visit.page, "This page is not shared")).toBeVisible();
  await visit.page.goto(`${known.team}/${known.budget}`);
  await expect(title(visit.page, "Budget")).toBeVisible();
  await visit.page.context().close();
});

test("2. the address from the list opens the page, the list says when it was opened, and the log who asked", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  await page.goto(pageAddress(known.plan));
  await expect(heading(page, "Plan")).toBeVisible();
  const part = await publicPart(page, "Plan");

  // By the keyboard alone: the button of the row, and Escape.
  await linkRow(part, "Press")
    .getByRole("button", { name: "Copy address of the link “Press”" })
    .focus();
  await page.keyboard.press("Enter");
  const shown = shownAddress(page);
  const field = shown.getByRole("textbox", { name: "Address" });
  await expect(field).toHaveValue(ADDRESS);
  const again = pathOf(await field.inputValue());
  expect(again).toBe(known.press);
  await page.keyboard.press("Escape");
  await expect(shown).toBeHidden();

  const visit = await visitor(browser);
  await visit.page.goto(again);
  await expect(title(visit.page, "Plan")).toBeVisible();
  await visit.page.context().close();

  // The open list asks again every few seconds: this link was opened, and the other was not.
  await expect(linkRow(part, "Press")).toContainText(/Opened once, the last time/, {
    timeout: 40_000,
  });
  await expect(linkRow(part, "Team")).toContainText("Never opened.");
  await page.keyboard.press("Escape");

  // Reading an address again is written down, with who did it and for which page.
  await page.goto("/w/family/settings/audit");
  await expect(page.getByRole("table", { name: "Audit log of Family" })).toContainText(
    "Ana had the address of a public link of the page Plan shown again.",
  );
  expect(await page.content()).not.toContain(known.press.split("/").at(-1) ?? "");
});

test("3. a new address takes the place of the old one, and a link ends without the other", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const visit = await visitor(browser);
  await page.goto(pageAddress(known.plan));
  await expect(heading(page, "Plan")).toBeVisible();
  const part = await publicPart(page, "Plan");

  await linkAction(page, part, "the link “Press”", "New address…");
  const question = page.getByRole("alertdialog", {
    name: "Make a new address for the link “Press”?",
  });
  await expect(question).toContainText("The address you gave out before stops working at once");
  await expectAccessible(page);
  await question.getByRole("button", { name: "Make new address" }).click();
  const shown = shownAddress(page);
  const field = shown.getByRole("textbox", { name: "Address" });
  await expect(field).toHaveValue(ADDRESS);
  const fresh = pathOf(await field.inputValue());
  expect(fresh).not.toBe(known.press);
  await shown.getByRole("button", { name: "Done" }).click();
  await expect(shown).toBeHidden();
  // The old one opens nothing, like an address that never was one. The new one opens the page.
  await visit.page.goto(known.press);
  await expect(title(visit.page, GONE)).toBeVisible();
  await visit.page.goto(fresh);
  await expect(title(visit.page, "Plan")).toBeVisible();

  // "Team" ends, and "Press" goes on: the page is still public.
  await linkAction(page, part, "the link “Team”", "End link…");
  const ending = page.getByRole("alertdialog", { name: "End the link “Team” of “Plan”?" });
  await expect(ending).toContainText("The other links of this page go on working.");
  await ending.getByRole("button", { name: "End link" }).click();
  await expect(ending).toBeHidden();
  await expect(part.getByRole("listitem")).toHaveCount(1);
  await visit.page.goto(known.team);
  await expect(title(visit.page, GONE)).toBeVisible();
  await visit.page.goto(fresh);
  await expect(title(visit.page, "Plan")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(badge(page)).toBeVisible();
  await expect(row(page, "Plan")).toHaveAccessibleDescription("Public");

  // The last one ends, and the mark goes with it.
  const again = await publicPart(page, "Plan");
  await linkAction(page, again, "the link “Press”", "End link…");
  const last = page.getByRole("alertdialog", { name: "End the link “Press” of “Plan”?" });
  await expect(last).not.toContainText("The other links");
  await last.getByRole("button", { name: "End link" }).click();
  await expect(again.getByRole("listitem")).toHaveCount(0);
  // The row has gone with the menu that asked. The keyboard is still in the dialog, which closes with it.
  await expect(newLink(again)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(badge(page)).toHaveCount(0);
  await expect(row(page, "Plan")).toHaveAccessibleDescription("");
  await visit.page.goto(fresh);
  await expect(title(visit.page, GONE)).toBeVisible();
  await visit.page.context().close();
});

test("4. a page has twenty links at most, and all of them end at once", async ({ page }) => {
  await signIn(page, ana);
  for (let number = 1; number <= 20; number += 1) {
    await link(page, known.plan, "page", `Link ${number}`);
  }
  const more = await call(page, `POST ${P}/public-links`, {
    path: await path(page, known.plan),
    body: { name: null, shows: "page", ends_at: null },
  });
  expect(more.status).toBe(409);
  expect(read(more.body, "message")).toBe(
    "a page has at most 20 public links: end one that is not needed any more",
  );

  await page.goto(pageAddress(known.plan));
  await expect(heading(page, "Plan")).toBeVisible();
  const part = await publicPart(page, "Plan");
  await expect(part.getByRole("listitem")).toHaveCount(20);
  await expect(part.getByRole("listitem").first()).toContainText("Link 20");
  await expect(newLink(part)).toBeDisabled();
  await expect(part).toContainText(
    "A page has at most 20 public links. End one that is not needed any more to make a new one.",
  );
  await expectAccessible(page);
  // On a phone the list fits as well.
  await page.setViewportSize({ width: 390, height: 844 });
  await expectFits(page);
  await expectAccessible(page);

  await part.getByRole("button", { name: "End all links…" }).click();
  const all = page.getByRole("alertdialog", { name: "End all 20 public links of “Plan”?" });
  await all.getByRole("button", { name: "End all links" }).click();
  await expect(all).toBeHidden();
  await expect(part.getByRole("listitem")).toHaveCount(0);
  await expect(newLink(part)).toBeEnabled();
});
