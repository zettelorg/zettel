/**
 * The pages of the app itself, which is the screen that chooses a server. They are served under a scheme of
 * the app's own instead of `file:`, so that the screen has an address that names it exactly, and so that
 * the app never needs a page to read files (`grantFileProtocolExtraPrivileges` in `scripts/fuses.ts`).
 */
import { readFile } from "node:fs/promises";
import { join } from "node:path";

import { protocol, type Session } from "electron";

import { PICKER_SCHEME } from "../shared/picker.ts";

import { fileFor } from "./page-files.ts";

/** The folder of the built files, in which this script is. */
const HERE = __dirname;

/**
 * Says, before the app is ready, that pages under the scheme have an origin of their own, as pages of
 * `https` have.
 */
export function declareScheme(): void {
  protocol.registerSchemesAsPrivileged([
    { scheme: PICKER_SCHEME, privileges: { standard: true, secure: true } },
  ]);
}

/** Serves the pages in one session: the one of the screen, and no other. */
export function servePages(place: Session): void {
  place.protocol.handle(PICKER_SCHEME, async (request) => {
    const found = request.method === "GET" ? fileFor(request.url) : null;
    if (found === null) return new Response(null, { status: 404 });
    const [file, type] = found;
    const bytes = await readFile(join(HERE, file));
    return new Response(new Uint8Array(bytes), {
      headers: { "content-type": type, "cache-control": "no-store" },
    });
  });
}
