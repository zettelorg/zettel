import { applyAwarenessUpdate, Awareness, removeAwarenessStates } from "y-protocols/awareness";
import type * as Y from "yjs";

import { parseId } from "@/api/boundary";
import type { PresentPerson } from "@/api/types";

import { writePresence } from "./codec";

/** Marks what came from the server, so that it is not sent back. */
const FROM_SERVER = { name: "server" };

const COLORS = 8;

/** What the server wrote into `user` of somebody's state, or `null` when it is not that. */
function personIn(state: Record<string, unknown> | undefined): PresentPerson | null {
  const user: unknown = state?.["user"];
  if (typeof user !== "object" || user === null) return null;
  if (!("user_id" in user && "name" in user && "color" in user)) return null;
  const { user_id: id, name, color } = user;
  const userId = typeof id === "string" ? parseId("UserId", id) : null;
  if (userId === null || typeof name !== "string" || typeof color !== "number") return null;
  const known = Number.isInteger(color) && color >= 1 && color <= COLORS;
  return known ? { user_id: userId, name, color } : null;
}

/** What the caret plugin gets as `user`: a name, and which of the eight colours. */
export interface CaretUser {
  name: string;
  /**
   * The plugin draws nobody without a colour written as `#rrggbb`. Ours are tokens that differ by
   * theme, chosen by `tone`, so this is the same for everybody and nothing reads it.
   */
  color: "#000000";
  /** 1 to 8. */
  tone: number;
}

/** Which of the eight colours a caret has, read from what the plugin hands its builders. */
export function caretTone(user: unknown): number {
  const tone: unknown = typeof user === "object" && user !== null && "tone" in user ? user.tone : 1;
  return typeof tone === "number" ? tone : 1;
}

/**
 * The states of a page as y-protocols keeps them, and as the caret plugin can draw them. The server
 * writes who somebody is as a `PresentPerson`, whose colour is a number. The plugin asks `getStates`
 * and wants a name and a colour as text, so there each state has a `CaretUser` in place of the
 * person. A state without a person the server vouches for is left out: no caret is drawn for it.
 */
class Carets extends Awareness {
  constructor(doc: Y.Doc) {
    super(doc);
    // y-protocols forgets whoever was silent for 30 s, by a timer. A tab in the background has its
    // timers slowed down and would see everybody come and go. The server says who leaves.
    // The library types its timer as anything, so it is handed over as it is.
    const timer: unknown = this._checkInterval;
    Reflect.apply(clearInterval, undefined, [timer]);
  }

  override getStates(): Map<number, Record<string, unknown>> {
    const drawn = new Map<number, Record<string, unknown>>();
    for (const [client, state] of this.states) {
      const person = personIn(state);
      if (person === null) continue;
      const user: CaretUser = { name: person.name, color: "#000000", tone: person.color };
      drawn.set(client, { ...state, user });
    }
    return drawn;
  }
}

/**
 * Who else has the page open, and where their carets are. A state is per page view, so two tabs of one
 * person are two carets and one person. The server writes who somebody is: nothing that a browser says
 * about itself is believed, and this one says only where its caret is.
 *
 * A page that nobody looks at has no state: it is only kept warm.
 */
export class Presence {
  readonly awareness: Awareness;
  private people: readonly PresentPerson[] = [];
  private readonly send: (update: Uint8Array) => void;
  private readonly changed: () => void;

  constructor(doc: Y.Doc, send: (update: Uint8Array) => void, changed: () => void) {
    this.awareness = new Carets(doc);
    this.send = send;
    this.changed = changed;
    this.awareness.setLocalState(null);
    this.awareness.on("update", this.onUpdate);
  }

  private readonly onUpdate = (
    change: { added: number[]; updated: number[]; removed: number[] },
    origin: unknown,
  ): void => {
    const all = [...change.added, ...change.updated, ...change.removed];
    if (origin !== FROM_SERVER && all.includes(this.awareness.clientID)) this.tell();
    const people = this.read();
    const same =
      people.length === this.people.length &&
      people.every(({ user_id: id }, at) => id === this.people[at]?.user_id);
    if (same) return;
    this.people = people;
    this.changed();
  };

  private read(): PresentPerson[] {
    const seen = new Map<string, PresentPerson>();
    for (const [client, state] of this.awareness.states) {
      const person = client === this.awareness.clientID ? null : personIn(state);
      if (person !== null && !seen.has(person.user_id)) seen.set(person.user_id, person);
    }
    return [...seen.values()].sort((a, b) => a.name.localeCompare(b.name));
  }

  /** The people on the page, without this page view, each once, by name. */
  get present(): readonly PresentPerson[] {
    return this.people;
  }

  /**
   * Sends where this page view is, or that it is gone. Of its state only the caret goes out: the
   * plugin also notes when the text last had the focus, which is nobody else's to know.
   */
  tell(): void {
    const { awareness } = this;
    const client = awareness.clientID;
    const state = awareness.getLocalState();
    const cursor: unknown = state?.["cursor"] ?? null;
    this.send(
      writePresence([
        {
          client,
          clock: awareness.meta.get(client)?.clock ?? 0,
          state: JSON.stringify(state === null ? null : { cursor }),
        },
      ]),
    );
  }

  /**
   * Says where this page view is on a socket that is new. Under a higher number than before: others
   * take a state only when it is newer than the one they know, and they may know the last one.
   */
  renew(): void {
    const state = this.awareness.getLocalState();
    if (state !== null) this.awareness.setLocalState(state);
  }

  /** Somebody looks at the page. From now on others see this page view. */
  show(): void {
    if (this.awareness.getLocalState() === null) this.awareness.setLocalState({});
  }

  /** Nobody looks at the page any more. */
  leave(): void {
    if (this.awareness.getLocalState() !== null) this.awareness.setLocalState(null);
  }

  /** What the server passes on of the others. */
  receive(update: Uint8Array): void {
    applyAwarenessUpdate(this.awareness, update, FROM_SERVER);
  }

  /** The connection is gone, and with it everything that is known of the others. */
  forgetOthers(): void {
    const others = [...this.awareness.states.keys()].filter(
      (client) => client !== this.awareness.clientID,
    );
    removeAwarenessStates(this.awareness, others, FROM_SERVER);
    // With them what was known of their numbers: on the next socket theirs may begin lower.
    for (const client of others) this.awareness.meta.delete(client);
  }

  destroy(): void {
    this.awareness.off("update", this.onUpdate);
    this.awareness.destroy();
  }
}
