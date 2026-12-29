/**
 * The servers that this app remembers, and which of them is the chosen one. It is one small file in the
 * folder of the app's data, written whole each time.
 */
import { randomUUID } from "node:crypto";
import { mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";

import { ServerAddress } from "./server.ts";

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
/** The format of the file. Another number is a file of another version, which is not read. */
const VERSION = 1;
export const STORE_FILE = "servers.json";

/** The name of a remembered server. It also names where its cookies and its storage are kept. */
export class ServerId {
  readonly #text: string;

  private constructor(text: string) {
    this.#text = text;
  }

  get text(): string {
    return this.#text;
  }

  is(other: ServerId): boolean {
    return this.#text === other.#text;
  }

  static make(): ServerId {
    return new ServerId(randomUUID());
  }

  static read(raw: unknown): ServerId | null {
    return typeof raw === "string" && UUID.test(raw) ? new ServerId(raw) : null;
  }
}

export interface Remembered {
  readonly id: ServerId;
  readonly address: ServerAddress;
}

export interface Servers {
  readonly list: readonly Remembered[];
  readonly chosen: ServerId | null;
}

export const NONE: Servers = { list: [], chosen: null };

export function find(servers: Servers, id: ServerId): Remembered | null {
  return servers.list.find((server) => server.id.is(id)) ?? null;
}

/** The server that the app opens when it starts. */
export function chosen(servers: Servers): Remembered | null {
  return servers.chosen === null ? null : find(servers, servers.chosen);
}

/** Remembers an address and chooses it. An address that is known already keeps its name. */
export function remember(servers: Servers, address: ServerAddress): [Servers, Remembered] {
  const known = servers.list.find((server) => server.address.origin === address.origin);
  const server = known ?? { id: ServerId.make(), address };
  const list = known === undefined ? [...servers.list, server] : servers.list;
  return [{ list, chosen: server.id }, server];
}

export function choose(servers: Servers, id: ServerId): Servers {
  return find(servers, id) === null ? servers : { ...servers, chosen: id };
}

/** Takes a server off the list. If it was the chosen one, none is. */
export function forget(servers: Servers, id: ServerId): Servers {
  const list = servers.list.filter((server) => !server.id.is(id));
  const stays = servers.chosen !== null && !servers.chosen.is(id);
  return { list, chosen: stays ? servers.chosen : null };
}

function readServer(raw: unknown): Remembered | null {
  if (typeof raw !== "object" || raw === null || !("id" in raw && "origin" in raw)) return null;
  const id = ServerId.read(raw.id);
  const address = ServerAddress.remembered(raw.origin);
  return id === null || address === null ? null : { id, address };
}

/**
 * Reads the file. It is on a disk that others can write to, so every part is checked again: an entry that
 * is not an id with an address of `http` or `https` is dropped, and a file of another kind is empty.
 */
export function parse(text: string): Servers {
  let file: unknown;
  try {
    file = JSON.parse(text);
  } catch {
    return NONE;
  }
  if (typeof file !== "object" || file === null) return NONE;
  if (!("version" in file && "servers" in file && "chosen" in file)) return NONE;
  if (file.version !== VERSION || !Array.isArray(file.servers)) return NONE;
  const servers: unknown[] = file.servers;
  const list = servers.map(readServer).filter((server) => server !== null);
  const id = ServerId.read(file.chosen);
  return { list, chosen: id !== null && find({ list, chosen: null }, id) !== null ? id : null };
}

export function print(servers: Servers): string {
  const file = {
    version: VERSION,
    servers: servers.list.map(({ id, address }) => ({ id: id.text, origin: address.origin })),
    chosen: servers.chosen?.text ?? null,
  };
  return `${JSON.stringify(file, null, 2)}\n`;
}

/** What is remembered. A file that is not there, or cannot be read, is an empty list. */
export function load(path: string): Servers {
  try {
    return parse(readFileSync(path, "utf8"));
  } catch {
    return NONE;
  }
}

/** Writes the file beside itself first, so that a crash leaves the old one or the new one. */
export function save(path: string, servers: Servers): void {
  mkdirSync(dirname(path), { recursive: true });
  const beside = `${path}.new`;
  writeFileSync(beside, print(servers), { mode: 0o600 });
  renameSync(beside, path);
}
