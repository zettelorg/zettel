import { parseText } from "@/api/boundary";
import type { BlockId } from "@/api/types";

/**
 * What a block, or a mention, is called in its page. Every id that the editor reads from a document
 * or writes into one is read or made here, as a `BlockId`: by the rule of the server, which the
 * check has from the server itself (`parseText`). The server refuses a change that writes anything
 * else, and ends the connection of whoever sent it.
 */

/**
 * The id that a document holds for a block. `null` for none, and for a text that is no id: an older
 * document can hold one, and a block with such a name is a block without a name. Nothing is ever
 * kept or looked up under a text that was not read here.
 */
export const readId = (raw: unknown): BlockId | null =>
  typeof raw === "string" ? parseText("BlockId", raw) : null;

/**
 * A text that the program itself has put together as an id. It fails on one that is none: what a
 * document holds, or anybody brings along, is read with `readId`.
 */
export function madeId(text: string): BlockId {
  const id = readId(text);
  if (id === null) throw new Error("An id was made that is none");
  return id;
}

const ALPHABET = "0123456789abcdefghijklmnopqrstuvwxyz";
const ID_LENGTH = 12;

export type CreateId = () => BlockId;

/** `crypto.randomUUID` needs a secure context, which an installation on a plain-http LAN is not. */
export const createRandomId: CreateId = () => {
  const bytes = crypto.getRandomValues(new Uint8Array(ID_LENGTH));
  return madeId(Array.from(bytes, (byte) => ALPHABET.charAt(byte % ALPHABET.length)).join(""));
};

/** Never part of a generated block id. */
const COPY_SEPARATOR = ".";

/** Where a struct of a document was made, as Yjs counts. */
interface Made {
  client: number;
  clock: number;
}

/**
 * So much is left of the first id when a copy of a copy would get a longer id than there can be. What
 * names the copy itself has 34 characters at most, so a copy of that one fits again.
 */
const KEPT = 100;

/**
 * The id of a copy that could not be merged into the block it was copied from. It is derived, so
 * every client writes the same one, and it is an id however long the one it comes from is.
 */
export function copyId(id: BlockId, { client, clock }: Made): BlockId {
  const own = `${COPY_SEPARATOR}${client}-${clock}`;
  return readId(`${id}${own}`) ?? madeId(`${originalId(id).slice(0, KEPT)}${own}`);
}

/** The id of the block that a copy was copied from, or of the block itself. */
export const originalId = (id: BlockId): BlockId => readId(id.split(COPY_SEPARATOR)[0]) ?? id;

/** The id of a block that is made for lost text, by who wrote it and the clock of its first character. */
export const rescueName = ({ client, clock }: Made): BlockId => madeId(`r${client}-${clock}`);

/** Whose lost text a block was made for, and the clock of its first character. */
export function rescuedBy(id: BlockId | null): Made | null {
  const [, client, clock] = /^r(\d+)-(\d+)/.exec(id ?? "") ?? [];
  return client === undefined ? null : { client: Number(client), clock: Number(clock) };
}
