import type { Client } from "./client";
import type { Excused } from "./oracle";

/** How changes get from one client to the others. */
export interface Network {
  send: (from: number, update: Uint8Array) => void;
  /** Delivers something that waits, chosen by `pick` in [0, 1). False when nothing is waiting. */
  deliver: (pick: number) => boolean;
  /** Interrupts the connection of a client, or takes it up again. */
  toggleConnection: (client: number) => void;
  reconnectAll: () => void;
  /** What the server could not put back as it was, and nobody is to blame for. */
  readonly excused: Excused;
}

/**
 * Everybody sends to everybody and changes arrive in any order, so documents often wait for a
 * change that is still on its way. No server does this. It is here for what the guard does then.
 */
export class Shuffle implements Network {
  readonly excused = { links: "", plain: "" };
  private queue: { to: Client; update: Uint8Array }[] = [];
  private readonly clients: readonly Client[];

  constructor(clients: readonly Client[]) {
    this.clients = clients;
  }

  send(from: number, update: Uint8Array): void {
    for (const to of this.clients) if (to.index !== from) this.queue.push({ to, update });
  }

  deliver(pick: number): boolean {
    const [next] = this.queue.splice(Math.floor(pick * this.queue.length), 1);
    // Now and then all that waits for somebody comes at once, as after an interruption.
    const isAll = (pick * 1000) % 1 < 0.2;
    const also = this.queue.filter(({ to }) => isAll && to === next?.to);
    this.queue = this.queue.filter((one) => !also.includes(one));
    next?.to.receive([next, ...also].map(({ update }) => update));
    // Everybody has everything, which is as good as stored.
    if (this.queue.length === 0) for (const { guard } of this.clients) guard.stored();
    return next !== undefined;
  }

  /** An interruption is only a long delay. */
  toggleConnection(): void {
    return;
  }

  reconnectAll(): void {
    return;
  }
}
