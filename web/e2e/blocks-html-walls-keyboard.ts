import { expect, test } from "@playwright/test";

import { goInto, line, LISTENS, openRun, result, typeIn } from "./blocks-html-page.ts";

/** The keyboard is the reader's: `blocks-html-walls.ts` says where these are run. */

export function keyboard(): void {
  test("what somebody types in the page stays there, whatever a block tries", async ({ page }) => {
    // It asks for the keyboard all the time, in every way that a source has of its own.
    const wants = `${LISTENS}<script>
      let n = 0;
      setInterval(() => { (n++ % 2 ? i : j).focus(); window.focus(); }, 10);
    </script>`;
    await openRun(page, [{ html: `<input autofocus>${wants}` }, { line: "one" }, { line: "two" }]);
    // The reader was in the block just now, which is when a browser lets its scripts ask for more.
    await goInto(page);
    await result(page).locator("#j").click();
    await page.keyboard.press("q");
    await expect(result(page).locator("#got")).toHaveText("q");
    await typeIn(page, 0, " words");
    // Tab moves a line in, and the keyboard with it nowhere.
    await line(page, 1).click();
    await page.keyboard.press("End");
    await page.keyboard.press("Tab");
    await page.keyboard.type(" more", { delay: 25 });
    await expect(line(page, 0)).toHaveText("one words");
    await expect(line(page, 1)).toHaveText("two more");
    await expect(result(page).locator("#got")).toHaveText("q");
    // It never had it, not even for a moment: a block that takes it is ended.
    await expect(page.getByText(/they took the keyboard/)).toHaveCount(0);
  });

  test("a block that shows what is wrong with a field takes no letter from the page", async ({
    page,
  }) => {
    // Every field that can be wrong, shown as wrong all the time. A browser puts the keyboard there.
    const shows = `${LISTENS}<form id="f"><input id="r" required><select id="s" required><option value=""></option></select>
      <textarea id="a" required></textarea></form><p id="on"></p><script>
      const all = ["f", "r", "s", "a"].map((id) => document.getElementById(id));
      setInterval(() => {
        for (const one of all) one.reportValidity();
        all[1].setCustomValidity("no");
        document.getElementById("on").textContent = String(all[1].reportValidity());
      }, 10);
    </script>`;
    await openRun(page, [{ html: shows }, { line: "one" }]);
    // The answer is still given: the field is wrong.
    await expect(result(page).locator("#on")).toHaveText("false");
    const typed = " and forty letters that all stay in the page";
    await typeIn(page, 0, typed);
    await expect(line(page, 0)).toHaveText(`one${typed}`);
    await expect(result(page).locator("#got")).toHaveText("");
    await expect(page.getByText(/they took the keyboard/)).toHaveCount(0);
  });

  test("a pointer that comes to rest on a block does not let it have the keyboard", async ({
    page,
  }) => {
    const grows = `${LISTENS}<div id="room"></div><script>
      const room = document.getElementById("room");
      setTimeout(() => { room.style.height = "450px"; }, 300);
      setInterval(() => i.focus(), 10);
    </script>`;
    await openRun(page, [{ html: grows }, ...Array.from({ length: 8 }, () => ({ line: "line" }))]);
    // A click in the text below, which the block then grows under.
    await line(page, 2).click();
    const height = page.getByRole("slider", { name: "Height" });
    await expect
      .poll(async () => Number(await height.getAttribute("aria-valuenow")))
      .toBeGreaterThan(400);
    await page.keyboard.press("End");
    await page.keyboard.type(" mine", { delay: 25 });
    await expect(line(page, 2)).toHaveText("line mine");
    await expect(result(page).locator("#got")).toHaveText("");
  });

  test("the reader goes into a block with a press and comes out again, whatever it does about that", async ({
    page,
  }) => {
    const keeps = `${LISTENS}<script>
      for (const type of ["keydown", "keyup", "keypress"]) {
        addEventListener(type, (event) => { event.preventDefault(); event.stopImmediatePropagation(); }, true);
        document.addEventListener(type, (event) => event.stopPropagation(), true);
      }
      Object.defineProperty(KeyboardEvent.prototype, "key", { get: () => "x" });
      Event.prototype.preventDefault = () => undefined;
      Reflect.apply = () => undefined;
      document.open();
      document.write("<b>anew</b>");
      document.close();
      setInterval(() => i.focus(), 10);
    </script>`;
    await openRun(page, [{ line: "one" }, { html: keeps }]);
    const got = result(page).locator("#got");
    await expect(got).toBeAttached();
    await goInto(page);
    await page.keyboard.press("a");
    await expect(got).toHaveText("x");
    await expect(page.getByText("Escape leads back to the text.")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.getByRole("textbox", { name: "Page text" })).toBeFocused();
    await typeIn(page, 0, " and out");
    await expect(line(page, 0)).toHaveText("one and out");
    await expect(got).toHaveText("x");

    // The same by the keyboard alone, and out by a press beside it. Tab goes past the block.
    const enter = page.getByRole("button", { name: /^Use this block/ });
    await enter.focus();
    await page.keyboard.press("Tab");
    await expect(page.getByRole("slider", { name: "Height" })).toBeFocused();
    await enter.focus();
    await page.keyboard.press("Enter");
    // Our button has gone: it lies over the block only while the reader is not in it.
    await expect(enter).toHaveCount(0);
    await page.keyboard.press("b");
    await expect(got).toHaveText("x x");
    await typeIn(page, 0, "!");
    await expect(line(page, 0)).toHaveText("one and out!");
    await expect(got).toHaveText("x x");
  });

  test("the page ends a block that has got the keyboard past the lock in its frame", async ({
    page,
  }) => {
    // The empty page answers `focus()` with nothing. It comes without that here, as if a source had
    // found a way around it, and what is left is the page's own look at where the keyboard is.
    const lock = "if (isIn && hasKeyboard(document)) focus(this, options);";
    await page.route("**/sandbox/html", async (route) => {
      const response = await route.fetch();
      const shell = await response.text();
      expect(shell).toContain(lock);
      await route.fulfill({ response, body: shell.replace(lock, "focus(this, options);") });
    });
    const takes = `${LISTENS}<script>setInterval(() => i.focus(), 10);</script>`;
    await openRun(page, [{ html: takes }, { line: "one" }]);
    // The reader was in the block just now, which is when a browser lets its scripts ask for more.
    await goInto(page);
    await result(page).locator("#j").click();
    await line(page, 0).click();
    await expect(page.getByText(/they took the keyboard/)).toBeVisible();
    await typeIn(page, 0, " stays");
    await expect(line(page, 0)).toHaveText("one stays");
    await expect(result(page).locator("#got")).toHaveText("");
  });
}
