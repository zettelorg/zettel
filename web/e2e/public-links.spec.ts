import { Buffer } from "node:buffer";

import { expect, test } from "@playwright/test";

import { call, claim, expectFits, ORIGIN, pathOf, signIn } from "./support/app.ts";
import { expectAccessible } from "./support/axe.ts";
import {
  heading,
  makePage,
  menuOf,
  ownSpace,
  pageAddress,
  row,
  teamSpace,
  withoutReload,
} from "./support/pages.ts";
import {
  badge,
  GONE,
  inside,
  kept,
  link,
  linkAction,
  linkRow,
  main,
  makeLink,
  MEANS,
  newLink,
  P,
  path,
  png,
  publicPart,
  shownOnce,
  title,
  upload,
  visitor,
  write,
} from "./public-links-page.ts";

const ana = { name: "Ana", email: "ana@example.org", password: "correct horse battery" };

// Each test goes on where the last one ended, so after a failure the rest would say nothing.
test.describe.configure({ mode: "serial" });

/** What the tests learn on the way and need later. They run in order, on one server. */
const known = { plan: "", budget: "", notes: "", address: "" };

test("1. Ana makes a public link, and its address is shown to her once", async ({ page }) => {
  await claim(page, ana, "Family");
  const general = { in: "space", space_id: await teamSpace(page, "General") } as const;
  known.plan = await makePage(page, "Plan", general);
  known.budget = await makePage(page, "Budget", { in: "page", page_id: known.plan });
  known.notes = await makePage(page, "Notes", general);
  const presents = await makePage(page, "Presents", { in: "page", page_id: known.plan });
  const restricted = await call(page, `POST ${P}/access/restrict`, {
    path: await path(page, presents),
    body: { keep: "only_me" },
  });
  expect(restricted.status).toBe(204);
  const diary = await makePage(page, "Diary", { in: "space", space_id: await ownSpace(page) });
  const picture = await upload(page, known.plan, "dot.png", png, "image/png");
  const letter = await upload(
    page,
    known.plan,
    "letter.txt",
    Buffer.from("Dear all"),
    "text/plain",
  );
  await write(
    page,
    known.plan,
    [
      "# Goals",
      "We go by **train**. The [timetable](https://example.org/trains) says when.",
      `[Budget](zettel:page/${known.budget})`,
      `[Diary](zettel:page/${diary})`,
      `![A dot](zettel:file/${picture})`,
      `[letter.txt](zettel:file/${letter})`,
    ].join("\n\n"),
  );
  await write(page, known.budget, "Trains cost 240.");

  await page.goto(pageAddress(known.plan));
  await expect(heading(page, "Plan")).toBeVisible();
  await expect(badge(page)).toHaveCount(0);
  await expect(row(page, "Plan")).toHaveAccessibleDescription("");

  const part = await publicPart(page, "Plan");
  await expect(part).toContainText(
    "Anybody with the link can read this page. Pages below it that are restricted are not shown. This page has no link of its own.",
  );
  // This server has no secret key, so it keeps no address: as before, one is shown once.
  await makeLink(page, part, "Press");
  const once = shownOnce(page);
  const field = once.getByRole("textbox", { name: "Public link" });
  await expect(field).toHaveValue(/^http:\/\/localhost:8080\/shared\/[^/]+$/);
  known.address = pathOf(await field.inputValue());
  const secret = known.address.split("/").at(-1) ?? "";
  expect(secret.length).toBeGreaterThan(30);
  await expect(once).toContainText("This address is shown only this once.");
  await expect(once).toContainText("Works until somebody ends it.");
  // The address is in the field, and in nothing that outlives the dialog.
  expect(page.url()).not.toContain(secret);
  expect(await page.title()).not.toContain(secret);
  expect(await page.evaluate(kept)).not.toContain(secret);
  await expectAccessible(page);
  await once.getByRole("button", { name: "I have copied it" }).click();
  await expect(once).toBeHidden();

  // The server said so: the link is in the list, with everything about it but its address.
  const press = linkRow(part, "Press");
  await expect(press).toContainText("Shows this page and the pages below it.");
  await expect(press).toContainText("Kept by you.");
  await expect(press).toContainText("Never opened.");
  // Why it cannot be copied is said in its row, with the way to another address.
  await expect(press).toContainText("this server has not kept it. So it cannot be copied here.");
  await expect(press.getByRole("button", { name: /^Copy address/ })).toHaveCount(0);
  await expect(press.getByRole("button", { name: "New address…" })).toBeVisible();
  expect(await page.content()).not.toContain(secret);
  await expectAccessible(page);
  await page.keyboard.press("Escape");

  // The mark, on the page and on every page below it that the link shows.
  await expect(badge(page)).toBeVisible();
  await expect(page.getByRole("banner").getByTitle(MEANS)).toBeVisible();
  await expect(row(page, "Plan")).toHaveAccessibleDescription("Public");
  await row(page, "Plan").focus();
  await page.keyboard.press("ArrowRight");
  await expect(row(page, "Budget")).toHaveAccessibleDescription("Public");
  await expect(row(page, "Presents")).toHaveAccessibleDescription("");
  await expect(row(page, "Notes")).toHaveAccessibleDescription("");
  await page.goto(pageAddress(known.budget));
  await expect(heading(page, "Budget")).toBeVisible();
  await expect(badge(page)).toBeVisible();

  // A phone's bar has no room for the word: the Share button carries the globe there, and
  // nothing is drawn over the name of the page.
  const globe = page
    .getByRole("button", { name: "Share", exact: true })
    .locator("svg.lucide-globe");
  await expect(globe).toBeHidden();
  await page.setViewportSize({ width: 390, height: 844 });
  await expect(globe).toBeVisible();
  const folded = page.getByRole("button", { name: "Pages above this one" });
  await expect(folded).toBeVisible();
  const [button, name] = await Promise.all([
    folded.boundingBox(),
    page
      .getByRole("navigation", { name: "Breadcrumb" })
      .locator("[aria-current=page]")
      .boundingBox(),
  ]);
  expect((button?.x ?? Infinity) + (button?.width ?? 0)).toBeLessThanOrEqual(name?.x ?? 0);
});

test("2. somebody without an account reads the page and the pages below it, and gets nothing else", async ({
  browser,
}) => {
  const { page, asked, sockets } = await visitor(browser);
  const answer = await page.goto(known.address);
  expect(answer?.status()).toBe(200);
  expect(answer?.headers()["x-robots-tag"]).toContain("noindex");
  expect(answer?.headers()["referrer-policy"]).toBe("no-referrer");
  await expect(title(page, "Plan")).toBeVisible();
  await expect(page).toHaveTitle("Plan · Zettel");
  await expect(page.locator('meta[name="robots"]')).toHaveAttribute("content", /noindex/);

  // The text, drawn as a member reads it.
  const text = page.getByRole("article");
  // The title of the page is the first heading, so the largest one of its text is the second.
  await expect(text.getByRole("heading", { level: 2, name: "Goals" })).toBeVisible();
  await expect(text.getByText("train", { exact: true })).toBeVisible();
  await expect(text.getByRole("link", { name: "timetable" })).toHaveAttribute(
    "href",
    "https://example.org/trains",
  );
  // A page that the link shows is a way to it. One that it does not show is grey words, without
  // its title and without an address.
  await expect(text.getByRole("link", { name: "Budget" })).toHaveAttribute(
    "href",
    `${known.address}/${known.budget}`,
  );
  await expect(text.getByText("a page that is not shared here")).toBeVisible();
  await expect(text).not.toContainText("Diary");
  // The picture and the file come by the link, and from nowhere else.
  const picture = text.getByRole("img", { name: "A dot" });
  await expect(picture).toHaveAttribute("src", /^\/api\/shared\//);
  await expect(picture).toHaveJSProperty("naturalWidth", 1);
  await expect(text.getByRole("link", { name: /letter\.txt/ })).toHaveAttribute(
    "href",
    /^\/api\/shared\/.*disposition=attachment/,
  );

  // The pages below: the one that everybody with the page can open, and not the restricted one.
  await expect(inside(page).getByRole("link")).toHaveText(["Budget"]);
  await expect(page.getByRole("contentinfo")).toContainText(
    "This page is shared from Zettel by a public link. Anybody who has its address can read it, without an account. Nobody can change it from here.",
  );
  // Nothing of the app: no sidebar, nothing to sign in with, nothing to write in.
  await expect(page.getByRole("tree")).toHaveCount(0);
  await expect(page.getByRole("textbox")).toHaveCount(0);
  await expect(page.locator("[contenteditable]")).toHaveCount(0);
  await expectFits(page);
  await expectAccessible(page);

  // On to the page below without loading anything anew, and back up.
  const stillHere = await withoutReload(page);
  await inside(page).getByRole("link", { name: "Budget" }).click();
  await expect(page).toHaveURL(`${known.address}/${known.budget}`);
  await expect(title(page, "Budget")).toBeFocused();
  await expect(page).toHaveTitle("Budget · Zettel");
  await expect(page.getByRole("article")).toContainText("Trains cost 240.");
  const above = page.getByRole("navigation", { name: "Pages above this one" });
  await above.getByRole("link", { name: "Plan" }).click();
  await expect(page).toHaveURL(known.address);
  await expect(title(page, "Plan")).toBeVisible();
  await page.goBack();
  await expect(title(page, "Budget")).toBeVisible();
  await stillHere();

  // On a phone the same page fits.
  await page.setViewportSize({ width: 390, height: 844 });
  await expectFits(page);
  await expectAccessible(page);

  // All of it came from this server by the link: no session was asked for, no socket was opened,
  // and the browser keeps nothing of the visit.
  await expect.poll(() => asked.length).toBeGreaterThan(3);
  for (const address of asked) {
    const { origin, pathname } = new URL(address);
    expect(origin, address).toBe(ORIGIN);
    if (pathname.startsWith("/api/")) expect(pathname, address).toMatch(/^\/api\/shared\//);
  }
  expect(sockets).toEqual([]);
  expect(await page.evaluate(kept)).toBe('[[],[],""]');
  expect(await page.context().cookies()).toEqual([]);

  // The pages that the link does not show are not there for the visitor, by the app's address or by an id.
  await page.goto(`${known.address}/${known.notes}`);
  await expect(title(page, "This page is not shared")).toBeVisible();
  await page.getByRole("link", { name: "Go to the page that was shared" }).click();
  await expect(title(page, "Plan")).toBeVisible();
  await page.context().close();
});

test("3. a page that is moved below a public page becomes public only after a yes", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const visit = await visitor(browser);
  await visit.page.goto(known.address);
  await expect(inside(visit.page).getByRole("link")).toHaveText(["Budget"]);

  // By "Move to…".
  await menuOf(page, "Notes", "Move to…");
  const places = page.getByRole("dialog").getByRole("tree", { name: "Where to" });
  await places.getByRole("treeitem", { name: "Plan", exact: true }).click();
  const question = page.getByRole("alertdialog", { name: "Make “Notes” public?" });
  await expect(question).toContainText(
    "Anybody with the link of “Plan” will be able to read “Notes” and the pages below it, without an account. Pages below it that are restricted are not shown.",
  );
  await expectAccessible(page);
  await question.getByRole("button", { name: "Cancel" }).click();
  await expect(question).toBeHidden();
  // Nothing moved, and nothing says that something failed.
  await expect(row(page, "Notes")).toHaveAttribute("aria-level", "2");
  await expect(row(page, "Notes")).toHaveAccessibleDescription("");
  await expect(page.getByRole("alert")).toHaveCount(0);
  await visit.page.reload();
  await expect(inside(visit.page).getByRole("link")).toHaveText(["Budget"]);

  // By dragging: the same question, and this time a yes.
  await row(page, "Notes").dragTo(row(page, "Plan"));
  await expect(question).toBeVisible();
  // Behind the question the tree is hidden from whoever asks by role: it is asked for as it is drawn.
  await expect(page.locator('[role="treeitem"][aria-label="Notes"]')).toHaveAttribute(
    "aria-level",
    "2",
  );
  await question.getByRole("button", { name: "Move and make public" }).click();
  await expect(question).toBeHidden();
  await expect(row(page, "Notes")).toHaveAttribute("aria-level", "3");
  await expect(row(page, "Notes")).toHaveAccessibleDescription("Public");
  await expect(row(page, "Notes")).not.toHaveAttribute("aria-busy", "true");

  await visit.page.reload();
  await expect(inside(visit.page).getByRole("link")).toHaveText(["Budget", "Notes"]);
  await inside(visit.page).getByRole("link", { name: "Notes" }).click();
  await expect(title(visit.page, "Notes")).toBeVisible();
  await visit.page.context().close();
});

test("4. the admins see every link in the settings, and a link that is ended is gone for good", async ({
  page,
  browser,
}) => {
  await signIn(page, ana);
  const visit = await visitor(browser);
  await visit.page.goto(known.address);
  await expect(title(visit.page, "Plan")).toBeVisible();

  await page.goto("/w/family/settings/links");
  await expect(heading(page, "Public links")).toBeVisible();
  const listed = page.getByRole("row", { name: /^Plan/ });
  await expect(listed).toContainText(
    "“Press” · Shows the page and the pages below it · kept by Ana",
  );
  await expect(listed).toContainText("by Ana");
  await expect(page.getByRole("switch", { name: "Allow public links" })).toBeChecked();
  // The list says that the link was opened, and not by what address.
  await expect(async () => {
    await page.reload();
    // "Never" is still said of its end, and no longer of when it was opened last.
    await expect(listed.getByText("Never", { exact: true })).toHaveCount(1, { timeout: 2_000 });
  }).toPass({ timeout: 40_000 });
  expect(await page.content()).not.toContain(known.address);
  await expectFits(page);
  await expectAccessible(page);

  // Ended in the share dialog of the page, after a question.
  await listed.getByRole("link", { name: "Plan" }).click();
  await expect(heading(page, "Plan")).toBeVisible();
  const part = await publicPart(page, "Plan");
  await expect(linkRow(part, "Press")).toContainText(/Opened .+, the last time/);
  await linkAction(page, part, "the link “Press”", "End link…");
  const question = page.getByRole("alertdialog", { name: "End the link “Press” of “Plan”?" });
  await expect(question).toContainText(
    "This cannot be undone: an ended link never works again, and a new link has a new address.",
  );
  // Not ended before the yes: whoever has the address still reads the page.
  await visit.page.reload();
  await expect(title(visit.page, "Plan")).toBeVisible();
  await question.getByRole("button", { name: "End link" }).click();
  await expect(question).toBeHidden();
  await expect(part.getByRole("listitem")).toHaveCount(0);
  await expect(newLink(part)).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(badge(page)).toHaveCount(0);
  await row(page, "Plan").focus();
  await page.keyboard.press("ArrowRight");
  await expect(row(page, "Budget")).toBeVisible();
  for (const name of ["Plan", "Budget", "Notes"]) {
    await expect(row(page, name)).toHaveAccessibleDescription("");
  }

  // The visitor who has the page open loses it with the next step, and whoever opens the address
  // anew gets the same page as for an address that never was a link.
  await inside(visit.page).getByRole("link", { name: "Budget" }).click();
  await expect(title(visit.page, GONE)).toBeVisible();
  await visit.page.goto(known.address);
  await expect(title(visit.page, GONE)).toBeVisible();
  await expect(visit.page).toHaveTitle("Zettel");
  const ended = await main(visit.page).innerText();
  await visit.page.goto(`/shared/${"0".repeat(64)}`);
  await expect(title(visit.page, GONE)).toBeVisible();
  expect(await main(visit.page).innerText()).toBe(ended);
  await visit.page.goto(`${known.address}/${known.budget}`);
  await expect(title(visit.page, GONE)).toBeVisible();
  await expectFits(visit.page);
  await expectAccessible(visit.page);

  // A new link for the same page has another address, and the old one stays dead.
  const { address: second } = await link(page, known.plan, "page");
  expect(second).not.toBe(known.address);
  await visit.page.goto(known.address);
  await expect(title(visit.page, GONE)).toBeVisible();
  // It shows the page alone: the pages below are no way to go on, and are not there by their id.
  await visit.page.goto(second);
  await expect(title(visit.page, "Plan")).toBeVisible();
  await expect(inside(visit.page)).toHaveCount(0);
  await expect(visit.page.getByRole("article")).toContainText("a page that is not shared here");
  await visit.page.goto(`${second}/${known.budget}`);
  await expect(title(visit.page, "This page is not shared")).toBeVisible();

  // An admin ends it from the list, and then turns public links off for the workspace.
  await page.goto("/w/family/settings/links");
  const unnamed = "the public link without a name of “Plan”";
  await page.getByRole("button", { name: `Actions for ${unnamed}` }).click();
  await page.getByRole("menuitem", { name: "End link…" }).click();
  const sure = page.getByRole("alertdialog", { name: `End ${unnamed}?` });
  await sure.getByRole("button", { name: "End link" }).click();
  await expect(page.getByText("No public links")).toBeVisible();
  await visit.page.goto(second);
  await expect(title(visit.page, GONE)).toBeVisible();

  await page.getByRole("switch", { name: "Allow public links" }).click();
  const off = page.getByRole("alertdialog", { name: "Turn public links off in Family?" });
  await expect(off).toContainText("There is no public link now.");
  await off.getByRole("button", { name: "Turn off" }).click();
  await expect(off).toBeHidden();
  await expect(page.getByRole("switch", { name: "Allow public links" })).not.toBeChecked();
  await page.goto(pageAddress(known.plan));
  const closed = await publicPart(page, "Plan");
  await expect(closed).toContainText("Public links are turned off in this workspace.");
  await expect(newLink(closed)).toHaveCount(0);
  await visit.page.context().close();
});
