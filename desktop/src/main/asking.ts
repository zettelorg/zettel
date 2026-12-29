/**
 * What the app says to a person in a window of the system, where no page draws it: a question that has
 * to be answered before the app goes on, and words about something that did not work.
 */
import { dialog, type BrowserWindow } from "electron";

import { complain } from "./safely.ts";

/** What a person answered who was asked about a page that holds back its own end. */
export type Leaving = "leave" | "stay";

const BUTTONS = ["Leave", "Stay"];
const STAY = 1;

/**
 * Asks, and waits for the answer. The page said that something in it is not saved, and no more than
 * that, so the words are the app's. Closing the question is staying.
 */
export function askToLeave(window: BrowserWindow): Leaving {
  const choice = dialog.showMessageBoxSync(window, {
    type: "question",
    buttons: BUTTONS,
    defaultId: STAY,
    cancelId: STAY,
    title: "Zettel",
    message: "Some changes are not saved yet.",
    detail: "They are lost if you leave now.",
  });
  return choice === STAY ? "stay" : "leave";
}

/** Says that something did not work, and goes on without waiting for whoever reads it. */
export function tell(message: string, detail: string): void {
  dialog
    .showMessageBox({ type: "error", title: "Zettel", message, detail })
    .catch((error: unknown) => {
      complain("a message could not be shown", error);
    });
}

/** Says why the app does not start, to somebody who started it where nobody reads what it writes. */
export function tellRefusal(said: string): void {
  dialog.showErrorBox("Zettel", said);
}
