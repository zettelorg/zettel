import { behaviourOf, errorCode } from "./errors";

/** What an ordinary request says about something whose socket was refused. */
export type Refusal =
  /** It answered: the socket was refused for another reason, worth another try. */
  | "there"
  | "signed_out"
  /** Gone, or not for this person. */
  | "missing"
  /** The text of the page cannot be read. */
  | "damaged"
  /** The server could not be asked. */
  | "unknown";

/**
 * A browser does not tell why a WebSocket was refused: a session that ended overnight looks like a
 * server that is down. Asking for the thing itself with an ordinary request tells them apart.
 */
export async function whyRefused(ask: () => Promise<unknown>): Promise<Refusal> {
  try {
    await ask();
    return "there";
  } catch (error) {
    if (errorCode(error) === "page_damaged") return "damaged";
    const behaviour = behaviourOf(error);
    if (behaviour === "sign_in") return "signed_out";
    return behaviour === "page" ? "missing" : "unknown";
  }
}
