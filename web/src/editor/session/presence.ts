import {
  applyAwarenessUpdate,
  Awareness,
  encodeAwarenessUpdate,
  removeAwarenessStates,
} from "y-protocols/awareness";
import type * as Y from "yjs";

import { parseId } from "@/api/boundary";
import type { PresentPerson } from "@/api/types";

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

/** Somebody's caret on this page, for whoever draws it. */
export const caretOwner = (user: unknown): PresentPerson | null =>
  typeof user === "object" && user !== null ? personIn({ user }) : null;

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
    this.awareness = new Awareness(doc);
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
    for (const [client, state] of this.awareness.getStates()) {
      const person = client === this.awareness.clientID ? null : personIn(state);
      if (person !== null && !seen.has(person.user_id)) seen.set(person.user_id, person);
    }
    return [...seen.values()].sort((a, b) => a.name.localeCompare(b.name));
  }

  /** The people on the page, without this page view, each once, by name. */
  get present(): readonly PresentPerson[] {
    return this.people;
  }

  /** Sends where this page view is, or that it is gone. */
  tell(): void {
    const { awareness } = this;
    this.send(encodeAwarenessUpdate(awareness, [awareness.clientID]));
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
    const others = [...this.awareness.getStates().keys()].filter(
      (client) => client !== this.awareness.clientID,
    );
    removeAwarenessStates(this.awareness, others, FROM_SERVER);
  }

  destroy(): void {
    this.awareness.off("update", this.onUpdate);
    this.awareness.destroy();
  }
}
