/**
 * What the screen that chooses a server can ask for. An address becomes a remembered server by one way only:
 * it is checked here, and the screen gets a ticket for that check, which it hands back to have it remembered.
 * So a page cannot have an address remembered that nothing has checked.
 */
import { randomUUID } from "node:crypto";

import { app } from "electron";

import { LIMITS } from "../shared/bridge.ts";
import type { Checked, ListedServer, ZettelPicker } from "../shared/picker.ts";

import { ask } from "./ask.ts";
import { ServerAddress, TypedAddress, type Found } from "./server.ts";
import { wipe } from "./sessions.ts";
import { RELEASES, type Shell } from "./shell.ts";
import { captureCommand, keysShown } from "./keys.ts";
import { choose, find, forget, remember, ServerId, type Remembered } from "./store.ts";

function listed(shell: Shell): ListedServer[] {
  const { list, chosen } = shell.servers;
  return list.map(({ id, address }) => ({
    id: id.text,
    origin: address.origin,
    plain: address.plain,
    chosen: chosen?.is(id) ?? false,
  }));
}

function known(shell: Shell, raw: string): Remembered | null {
  const id = ServerId.read(raw);
  return id === null ? null : find(shell.servers, id);
}

export function pickerOf(shell: Shell): ZettelPicker {
  /** The newest check, which is the only one that can be remembered. */
  let checked: { readonly ticket: string; readonly found: Found } | null = null;

  /** After the answer has gone to the screen, which the window of the server takes the place of. */
  const thenShow = (server: Remembered): void => {
    setImmediate(() => {
      shell.showServer(server);
    });
  };

  return {
    status: () =>
      Promise.resolve({
        version: app.getVersion(),
        releases: RELEASES,
        shortcut: {
          keys: keysShown(process.platform),
          state: shell.shortcut,
          command: captureCommand(process, process.execPath),
        },
        problem: shell.problem,
      }),
    servers: () => Promise.resolve(listed(shell)),
    check: async (address): Promise<Checked> => {
      checked = null;
      if (address.length > LIMITS.address) return { kind: "refused", why: "not_an_address" };
      const typed = TypedAddress.read(address);
      if (typeof typed === "string") return { kind: "refused", why: typed };
      const found = await ServerAddress.check(typed, ask);
      if (typeof found === "string") return { kind: "refused", why: found };
      checked = { ticket: randomUUID(), found };
      const { origin, plain } = found.address;
      const version = found.version?.text ?? null;
      return { kind: "found", ticket: checked.ticket, origin, version, plain };
    },
    remember: (ticket) => {
      if (checked?.ticket !== ticket) return Promise.resolve(false);
      const [servers, server] = remember(shell.servers, checked.found.address);
      checked = null;
      shell.keep(servers);
      thenShow(server);
      return Promise.resolve(true);
    },
    open: (raw) => {
      const server = known(shell, raw);
      if (server === null) return Promise.resolve(false);
      shell.keep(choose(shell.servers, server.id));
      thenShow(server);
      return Promise.resolve(true);
    },
    forget: async (raw) => {
      const server = known(shell, raw);
      if (server === null) return false;
      shell.keep(forget(shell.servers, server.id));
      await wipe(server);
      return true;
    },
    showReleases: () => {
      shell.showReleases();
      return Promise.resolve();
    },
  };
}
