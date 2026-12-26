import { describe, expect, it } from "vitest";
import * as Y from "yjs";

import { moveUp } from "../../flat/moving";
import type { ClockRange } from "../../collab/rescue";
import { type Client, onLocalUpdate, type } from "../client";
import { closeClientsAfterEach, openClient, outline, runAt } from "../pair";
import { block, seedPage } from "../seed";
import { Browser } from "./browser";
import type { ToBrowser, ToServer } from "./messages";
import { type Peer, Room } from "./room";

closeClientsAfterEach();

const page = seedPage([block("x", "one"), block("y", "two"), block("z", "three")]);

/** A browser and its socket. */
class Person {
  readonly client: Client;
  readonly browser: Browser;
  readonly refused: Uint8Array[] = [];
  private readonly inbox: ToBrowser[] = [];
  private peer: Peer | null = null;
  private putBack: readonly ClockRange[] = [];
  private readonly room: Room;

  constructor(room: Room, clientId: number) {
    this.room = room;
    this.client = openClient(page, { index: clientId, clientId });
    this.browser = new Browser(this.client);
    onLocalUpdate(this.client, (update) => this.browser.edit(update));
    this.connect();
  }

  leave(): void {
    if (this.peer) this.room.leave(this.peer);
    this.peer = null;
    this.browser.disconnect();
  }

  connect(): void {
    this.browser.connect((message) => this.toServer(message));
    this.read();
  }

  toServer(message: ToServer): void {
    if (message.type === "join") {
      this.peer = this.room.join(message, (answer) => this.inbox.push(answer));
    } else if (message.type === "putBack") {
      this.putBack = message.clocks;
    } else if (this.peer && !this.room.receive(this.peer, message.update, this.putBack)) {
      this.refused.push(message.update);
    }
  }

  type(line: number, offset: number, text: string): void {
    type(this.client, line, offset, text);
    this.browser.flush();
  }

  /** Everything the server said meanwhile. */
  read(): void {
    for (const message of this.inbox.splice(0)) this.browser.receive(message);
  }
}

function people(room: Room) {
  const [ana, bob, mallory] = [10, 20, 30].map((id) => new Person(room, id));
  if (!ana || !bob || !mallory) throw new Error("Three people were expected");
  const save = () => {
    room.save();
    for (const person of [ana, bob, mallory]) person.read();
  };
  return { ana, bob, mallory, save };
}

it("a change under Ana's client id by somebody else is refused, and Ana's text stays", () => {
  const room = new Room(page);
  const { ana, bob, mallory, save } = people(room);
  ana.type(0, 3, " more");

  // Yjs takes what comes under an id for what its owner wrote, and drops the real text as known.
  const forger = openClient(page, { clientId: ana.client.doc.clientID });
  type(forger, 0, 0, "x".repeat(20));
  const forged = Y.encodeStateAsUpdate(forger.doc, Y.encodeStateVectorFromUpdate(page));
  mallory.toServer({ type: "update", update: forged });
  expect(mallory.refused).toEqual([forged]);

  ana.type(1, 3, " again");
  save();
  for (const { client } of [ana, bob, mallory]) {
    expect(outline(client)).toBe("one more | two again | three");
  }
  expect(ana.browser.isSaved).toBe(true);
});

it("nobody hears of an edit before it is stored, and a crash loses nothing", () => {
  const room = new Room(page);
  const { ana, bob, save } = people(room);
  ana.type(0, 3, "!");
  bob.read();
  expect(outline(bob.client)).toBe("one | two | three");
  expect(ana.browser.isSaved).toBe(false);

  room.crash();
  for (const person of [ana, bob]) {
    person.leave();
    person.connect();
  }
  expect(outline(bob.client)).toBe("one | two | three");
  save();
  expect(outline(bob.client)).toBe("one! | two | three");
  expect(ana.browser.isSaved).toBe(true);
});

describe("text in a block that somebody moves without having seen it", () => {
  const moveSecondUp = ({ client, browser }: Person) => {
    runAt(client, 1, 0, moveUp);
    browser.flush();
  };

  it("comes back when its author has loaded the page again before the offline mover returns", () => {
    const room = new Room(page);
    const { ana, bob, save } = people(room);
    bob.leave();
    moveSecondUp(bob);
    ana.type(0, 3, " hour of work");
    save();
    ana.leave();
    ana.browser.reload(11);
    ana.connect();
    bob.connect();
    save();
    for (const { client } of [ana, bob]) {
      expect(outline(client)).toBe("two | one |  hour of work | three");
    }
  });

  it("is put back by the author's own page while that is open, once", () => {
    const room = new Room(page);
    const { ana, bob, save } = people(room);
    bob.leave();
    moveSecondUp(bob);
    ana.type(0, 3, "!");
    save();
    bob.connect();
    save();
    ana.browser.flush();
    save();
    room.endPatience();
    save();
    for (const { client } of [ana, bob]) expect(outline(client)).toBe("two | one! | three");
  });

  it("is put back by the server when an update repeated after a crash only looks like a rescue", () => {
    const room = new Room(page);
    const { ana, bob, save } = people(room);
    ana.type(0, 3, "!");
    moveSecondUp(bob);
    room.save();
    room.crash();
    ana.leave();
    // Sends the "!" again, and is gone before she sends what her page put back.
    ana.connect();
    ana.leave();
    bob.leave();
    bob.connect();
    save();
    expect(outline(bob.client)).toBe("two | one | ! | three");
  });
});

describe("a server that was put back to an older state", () => {
  it.each(["restored", "cleaned"])(
    "is noticed by a page whose own saved text is gone, %s",
    (how) => {
      const room = new Room(page);
      const { ana, save } = people(room);
      ana.type(0, 3, " saved");
      save();
      ana.type(1, 3, " later");
      save();
      expect(ana.browser.isSaved).toBe(true);
      room.restoreBackup(1);
      if (how === "cleaned") {
        const { bob } = people(room);
        for (const at of [0, 1]) bob.type(2, at, "x");
        room.save();
        room.clean();
      }
      ana.leave();
      ana.connect();
      expect(ana.browser.isRestored).toBe(true);
      ana.type(0, 0, "more");
      save();
      expect(ana.browser.isSaved).toBe(false);
      expect(outline(ana.client)).toBe("moreone saved | two later | three");
    },
  );
});
