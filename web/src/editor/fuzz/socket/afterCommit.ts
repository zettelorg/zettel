import type { ClockRange } from "../../collab/rescue";
import type { Client } from "../client";
import type { Network } from "../network";
import type { Excused } from "../oracle";
import { Rng } from "../rng";
import { Browser } from "./browser";
import type { ToBrowser, ToServer } from "./messages";
import { type Peer, Room } from "./room";

export interface Trouble {
  /** The server dies between storing and telling, or before storing. */
  crashes?: boolean;
  /** The database is away for a while. */
  outages?: boolean;
  /** The log is cleaned while people are away, so everybody who comes back gets a merged document. */
  forgets?: boolean;
  /** People load the page again, and nobody knows their former text as theirs. */
  reloads?: boolean;
}

interface Link {
  browser: Browser;
  peer: Peer | null;
  /** What the browser said about its next update. */
  putBack: readonly ClockRange[];
  up: ToServer[];
  down: ToBrowser[];
  connected: boolean;
}

const OUTAGE_STEPS = 25;
const FIRST_NEW_CLIENT = 700_000;

/** The page socket: a server that tells others of an edit only when it is stored. */
export class AfterCommit implements Network {
  private readonly room: Room;
  private readonly links: readonly Link[];
  private readonly trouble: Trouble;
  private outage = 0;
  private newClient = FIRST_NEW_CLIENT;

  constructor(clients: readonly Client[], page: Uint8Array, trouble: Trouble = {}) {
    const [first] = clients;
    this.room = new Room(page, first && first.doc.clientID % 20 < 10 ? "low" : "high");
    this.trouble = trouble;
    this.links = clients.map((client) => ({
      browser: new Browser(client),
      peer: null,
      putBack: [],
      up: [],
      down: [],
      connected: false,
    }));
    this.reconnectAll();
    // Everybody is there before the first edit.
    while (this.step(new Rng(0))) continue;
  }

  send(from: number, update: Uint8Array): void {
    this.links[from]?.browser.edit(update);
  }

  deliver(pick: number): boolean {
    const rng = new Rng(pick * 2 ** 32);
    this.disturb(rng);
    for (const { browser } of this.links) if (rng.chance(0.5)) browser.flush();
    if (this.step(rng)) return true;
    for (const { browser } of this.links) browser.flush();
    if (this.step(rng)) return true;
    // Nothing is on its way any more, so whatever still waits, waits for this.
    this.outage = 0;
    this.room.helpTheAbsent();
    this.room.save();
    if (this.step(rng)) return true;
    if (this.room.isWaiting) throw new Error("A page did not put back the text of its person");
    if (this.links.some(({ connected, browser }) => connected && !browser.isSaved)) {
      throw new Error("A browser has unsaved edits, and nothing is on its way");
    }
    return false;
  }

  private disturb(rng: Rng): void {
    if (this.outage > 0) this.outage -= 1;
    else if (rng.chance(0.3)) this.room.save();
    else if (this.trouble.outages && rng.chance(0.08)) this.outage = OUTAGE_STEPS;
    if (rng.chance(0.01)) this.room.endPatience();
    if (this.trouble.crashes && rng.chance(0.015)) this.crash();
    if (this.trouble.reloads && rng.chance(0.1)) this.reload(rng.pick(this.links));
  }

  /** Something arrives. False when nothing is on its way. */
  private step(rng: Rng): boolean {
    const arrivals = this.links.flatMap((link) => [
      ...(link.up.length > 0 ? [() => this.atServer(link)] : []),
      ...(link.down.length > 0 ? [() => this.atBrowser(link)] : []),
    ]);
    if (arrivals.length === 0) return false;
    rng.pick(arrivals)();
    return true;
  }

  private atServer(link: Link): void {
    const message = link.up.shift();
    if (message?.type === "join") {
      link.peer = this.room.join(message, (answer) => link.down.push(answer));
    } else if (message?.type === "putBack") {
      link.putBack = message.clocks;
    } else if (message && link.peer) {
      const { putBack } = link;
      link.putBack = [];
      if (!this.room.receive(link.peer, message.update, putBack)) {
        throw new Error("An honest update was refused");
      }
    }
  }

  private atBrowser(link: Link): void {
    const message = link.down.shift();
    if (message) link.browser.receive(message);
  }

  private crash(): void {
    this.room.crash();
    for (const link of this.links) {
      if (!link.connected) continue;
      this.disconnect(link);
      this.connect(link);
    }
  }

  private reload(link: Link): void {
    const isIdle = link.connected && link.up.length === 0 && link.down.length === 0;
    link.browser.flush();
    if (!isIdle || !link.browser.isSaved) return;
    this.disconnect(link);
    this.room.retire(link.browser.clientId);
    link.browser.reload(this.newClient);
    this.newClient += 1;
    this.connect(link);
  }

  get excused(): Excused {
    return this.room.excused;
  }

  private connect(link: Link): void {
    if (this.trouble.forgets) this.room.clean();
    link.connected = true;
    link.browser.flush();
    link.browser.connect((message) => link.up.push(message));
  }

  private disconnect(link: Link): void {
    if (link.peer) this.room.leave(link.peer);
    Object.assign(link, { peer: null, putBack: [], connected: false });
    link.up.length = 0;
    link.down.length = 0;
    link.browser.disconnect();
  }

  toggleConnection(client: number): void {
    const link = this.links[client];
    if (link?.connected) this.disconnect(link);
    else if (link) this.connect(link);
  }

  reconnectAll(): void {
    for (const link of this.links) if (!link.connected) this.connect(link);
  }
}
