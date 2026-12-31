import { screen, within } from "@testing-library/react";
import type { UserEvent } from "@testing-library/user-event";

import { timestamp } from "@/api/boundary";
import type { BlockChange, KeptVersion } from "@/api/types";
import type { MockHandlers } from "@/test/api-mock";
import {
  aBlock,
  added,
  aPageVersion,
  aVersion,
  changed,
  moved,
  removed,
  same,
} from "@/test/history";

import { addressOf, open, P, plan, titleField, type Served } from "./testing";

/** What the tests of the history of a page share: a server that has one, and the way into it. */

export const V = `${P}/versions`;

/** What the server finds different in a version, whatever it is compared with. */
export const someChanges: BlockChange[] = [
  same("Milk"),
  added("Bread"),
  removed("Butter"),
  changed("Six eggs", "Twelve eggs"),
  moved("Salt"),
];

/** A version that was kept a moment ago: it stands under "Today". */
export const today = (n: number, changes: Partial<KeptVersion> = {}) =>
  aVersion(n, { at: timestamp(new Date()), ...changes });

/** Plays the history of "Plan": its versions, and the same changes for every one of them. */
export function history(versions: KeptVersion[], more: MockHandlers = {}): MockHandlers {
  return {
    [`GET ${V}`]: () => ({ items: versions, next: null }),
    [`GET ${V}/{version_id}/changes`]: () => ({ blocks: someChanges }),
    [`GET ${P}/body`]: () => ({ version: aPageVersion("0"), blocks: [aBlock("Milk")] }),
    ...more,
  };
}

/** "Plan" as Ana, who may edit it, with its history open. */
export async function openHistory(served: Served) {
  const app = await open(addressOf(plan.node), served);
  await titleField();
  await app.user.click(screen.getByRole("button", { name: /^Edited/ }));
  return { ...app, dialog: await screen.findByRole("dialog", { name: "Version history" }) };
}

export const choice = (dialog: HTMLElement, name: RegExp | string) =>
  within(dialog).findByRole("radio", { name });

export async function choose(user: UserEvent, dialog: HTMLElement, name: RegExp | string) {
  const radio = await choice(dialog, name);
  await user.click(radio);
  return radio;
}

/** The marks of the text that is shown, each with its words. */
export const marks = (dialog: HTMLElement) =>
  [...dialog.querySelectorAll("[data-change]")].map(
    (line) => `${line.getAttribute("data-change")}: ${line.textContent}`,
  );
