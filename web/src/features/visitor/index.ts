/**
 * What somebody sees who opens a public link: one page to read, and the pages below it. They have
 * no account. Nothing here is part of the app that members use, and nothing of that app is
 * started for these addresses: no session is asked for, no socket is opened, and nothing is kept
 * in the browser. The code of the pages is fetched for an address that `isVisit`, and is in no
 * file that the app needs.
 */
import { lazy } from "react";

export { isVisit } from "./address";

export const VisitorApp = lazy(async () => ({ default: (await import("./app")).VisitorApp }));
