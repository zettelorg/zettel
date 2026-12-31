import { expect, type Page, test } from "@playwright/test";

import type { LinkPreviewList } from "../src/api/types.ts";
import { openWith } from "./blocks-html-page.ts";
import { shows } from "./embeds-page.ts";
import type { Plain } from "./support/app.ts";

/**
 * Whose a link is stands at the end of the name of its host. So a card that has less room than a
 * name is long shows the end of the name, and cuts off its beginning. This looks at what is drawn
 * and not at the letters, which are all in the page either way, and each engine draws them itself:
 * it runs in each, beside the walls.
 */

/** A name that begins as one site's and is another's, longer than a card is wide. */
const LONG = `accounts.google.com.${"signin-".repeat(14)}evil.example`;
const LONG_TOO = `login.bank.example.${"account-".repeat(14)}other.example`;

/** A card: where its link leads, and whose server answered when it was fetched. */
interface Card {
  href: string;
  answered: string;
}

const CARDS: Card[] = [
  { href: `https://${LONG}/login`, answered: "accounts.google.com" },
  { href: "https://sender.example/login", answered: LONG_TOO },
];

/**
 * What the server would say that it found behind these links. No server finds anything behind
 * names like these, so the list of the previews of the page is made up here.
 */
async function found(page: Page, cards: readonly Card[]): Promise<void> {
  const items = cards.map(({ href, answered }, index) => ({
    id: `0190b2f0-7c3a-7e4b-9a51-0242ac12000${index}`,
    href,
    state: "ready" as const,
    shown: {
      title: "Sign in",
      description: "Use your account",
      host: answered,
      picture: null,
      fetched_at: "2026-01-01T10:00:00Z",
    },
  }));
  const previews: Plain<LinkPreviewList> = { items, next: null };
  await page.route(/\/link-previews(\?|$)/, (route) =>
    route.request().method() === "GET" ? route.fulfill({ json: previews }) : route.fallback(),
  );
}

/** What is drawn of one name on a card. */
interface Drawn {
  name: string;
  /** Its last letters, which say whose it is: all of them are drawn where somebody sees them. */
  isEndInSight: boolean;
  isBeginningInSight: boolean;
}

/**
 * Measures the names on the card with this number, each with the letters that it has to end with.
 * What is in sight of a name is what every box around it that cuts off its content leaves of it, up
 * to the card.
 */
const MEASURE = `(index, ends) => {
  const card = document.querySelectorAll("a.link-card")[index];
  const boxOf = (thing) => {
    const { left, right, top, bottom } = thing.getBoundingClientRect();
    return { left, right, top, bottom };
  };
  const within = (box, room) =>
    box.right > box.left &&
    box.left >= room.left - 1 &&
    box.right <= room.right + 1 &&
    box.top >= room.top - 1 &&
    box.bottom <= room.bottom + 1;
  return [...card.querySelectorAll(".link-card-host bdi")].map((name, at) => {
    let room = boxOf(card);
    for (let around = name; around !== card; around = around.parentElement) {
      if (getComputedStyle(around).overflowX === "visible") continue;
      const box = boxOf(around);
      room = {
        left: Math.max(room.left, box.left),
        right: Math.min(room.right, box.right),
        top: Math.max(room.top, box.top),
        bottom: Math.min(room.bottom, box.bottom),
      };
    }
    const letters = name.firstChild;
    const whole = name.textContent;
    const end = ends[at];
    if (!whole.endsWith(end)) throw new Error(whole + " does not end with " + end);
    const drawn = (from, to) => {
      const range = document.createRange();
      range.setStart(letters, from);
      range.setEnd(letters, to);
      return boxOf(range);
    };
    return {
      name: whole,
      isEndInSight: within(drawn(whole.length - end.length, whole.length), room),
      isBeginningInSight: within(drawn(0, 1), room),
    };
  });
}`;

const drawnOn = (page: Page, index: number, ends: readonly string[]): Promise<Drawn[]> =>
  page.evaluate(`(${MEASURE})(${index}, ${JSON.stringify(ends)})`);

export function names(): void {
  test("a card shows the end of a name that is longer than its room, and cuts off the beginning", async ({
    page,
  }) => {
    await found(page, CARDS);
    await openWith(
      page,
      CARDS.map(({ href }) => ({ shows: "link_preview" as const, href, words: "Sign in" })),
    );
    // A window in which no engine has room for the whole of such a name, with the letters that it has.
    await page.setViewportSize({ width: 640, height: 720 });
    const cards = shows(page, "link_preview").locator("a.link-card");
    await expect(cards).toHaveCount(2);
    // A name that begins as another site's: its own end is there, and so is all of who answered.
    expect(await drawnOn(page, 0, ["evil.example", "accounts.google.com"])).toEqual([
      { name: LONG, isEndInSight: true, isBeginningInSight: false },
      { name: "accounts.google.com", isEndInSight: true, isBeginningInSight: true },
    ]);
    // The same for the name of a server that a link was sent on to.
    expect(await drawnOn(page, 1, ["sender.example", "other.example"])).toEqual([
      { name: "sender.example", isEndInSight: true, isBeginningInSight: true },
      { name: LONG_TOO, isEndInSight: true, isBeginningInSight: false },
    ]);
    // Whoever points at the line is told the whole of it.
    await expect(cards.nth(0).locator(".link-card-host")).toHaveAttribute(
      "title",
      `${LONG} (sent on to accounts.google.com)`,
    );
  });
}
