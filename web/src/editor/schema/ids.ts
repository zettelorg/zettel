const ALPHABET = "0123456789abcdefghijklmnopqrstuvwxyz";
const ID_LENGTH = 12;

export type CreateId = () => string;

/** `crypto.randomUUID` needs a secure context, which an installation on a plain-http LAN is not. */
export const createRandomId: CreateId = () => {
  const bytes = crypto.getRandomValues(new Uint8Array(ID_LENGTH));
  return Array.from(bytes, (byte) => ALPHABET.charAt(byte % ALPHABET.length)).join("");
};
