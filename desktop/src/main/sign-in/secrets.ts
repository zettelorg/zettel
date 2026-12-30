/** What the app makes for one sign-in through the browser of the system. */
import { createHash, randomBytes, timingSafeEqual } from "node:crypto";

/** As the server writes and reads every secret and every hash: 32 bytes in hex digits. */
const HEX = /^[0-9a-f]{64}$/;

export function isHex(text: string): boolean {
  return HEX.test(text);
}

/**
 * The secret that the app keeps, with its hash for the browser (RFC 7636, `S256`: here the hash is in hex
 * digits), and what it knows its own answer by. A code that another program sees is worth nothing to it
 * without the first, and an answer to a sign-in that this app did not begin has not the last.
 */
export class Secrets {
  readonly verifier: string;
  readonly challenge: string;
  readonly state: string;

  constructor() {
    this.verifier = randomBytes(32).toString("hex");
    this.challenge = createHash("sha256").update(this.verifier).digest("hex");
    this.state = randomBytes(32).toString("hex");
  }
}

/** Whether two texts of the same kind are the same one. It takes as long wherever they differ. */
export function same(one: string, other: string): boolean {
  if (!isHex(one) || !isHex(other)) return false;
  return timingSafeEqual(Buffer.from(one, "hex"), Buffer.from(other, "hex"));
}
