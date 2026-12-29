import type { Mistake } from "./mistake";
import type { DrawerPort, FromDrawer, Raw, Wanted } from "./protocol";

/** How often a worker that has a source is asked whether it is there. */
export const BEAT_MS = 1_000;

/**
 * How long a worker may answer nothing while it has a source, before it is ended. A worker that
 * waits for a file answers at once, so this is time that the library was busy, and a slow
 * connection never uses it up. The diagrams that our tests draw take a tenth of a second on a fast
 * machine, one of 300 boxes less, and the largest that were tried in earnest under two seconds; a
 * slow phone takes some four times as long. A source that is made to take long takes minutes.
 */
export const PATIENCE_MS = 8_000;

/** How many sources that were ended are known again, so that none of them is drawn a second time. */
const REMEMBERED = 50;

/** What comes of a source: a picture as the library gives it, or the reason why there is none. */
export type Answer = { is: "drawn"; raw: Raw } | { is: "mistaken"; mistake: Mistake };

const mistaken = (is: "lost" | "slow"): Answer => ({ is: "mistaken", mistake: { is } });

interface Job {
  wanted: Wanted;
  tell: (answer: Answer) => void;
}

export interface Asking {
  answer: Promise<Answer>;
  /** Takes the question back while it waits its turn. One that the worker has is finished. */
  drop: () => void;
}

/**
 * The door to the worker that draws, and the only one. **No source keeps the page's thread:** the
 * page posts a source here and gets an answer, and the library runs in the worker. One source at a
 * time, the others wait their turn. A worker that is busy with one for longer than `PATIENCE_MS` is
 * ended, the next source gets a new one, and the source that was ended is not drawn again: whoever
 * asks for it is told at once that it takes too long.
 */
export class Drawer {
  private readonly spawn: () => DrawerPort;
  private readonly waiting: Job[] = [];
  private readonly ended = new Set<string>();
  private current: Job | null = null;
  private port: DrawerPort | null = null;
  private beat: ReturnType<typeof setInterval> | null = null;
  private silent = 0;

  constructor(spawn: () => DrawerPort) {
    this.spawn = spawn;
  }

  ask(wanted: Wanted): Asking {
    let job: Job | null = null;
    const answer = new Promise<Answer>((tell) => {
      job = { wanted, tell };
      this.waiting.push(job);
    });
    this.next();
    return {
      answer,
      drop: () => {
        const at = job === null ? -1 : this.waiting.indexOf(job);
        if (at >= 0) this.waiting.splice(at, 1);
      },
    };
  }

  /** Gives the worker the next source, if it has none. */
  private next(): void {
    while (this.current === null) {
      const job = this.waiting.shift();
      if (job === undefined) return;
      if (this.ended.has(job.wanted.source)) job.tell(mistaken("slow"));
      else this.give(job);
    }
  }

  private give(job: Job): void {
    this.current = job;
    try {
      this.port ??= this.open();
      this.port.post({ is: "draw", ...job.wanted });
    } catch {
      // Where there are no workers there are no pictures.
      this.lose();
    }
  }

  private open(): DrawerPort {
    const port = this.spawn();
    // A worker that was ended says nothing more that counts.
    port.listen(
      (said) => {
        if (port === this.port) this.hear(said);
      },
      () => {
        if (port === this.port) this.lose();
      },
    );
    return port;
  }

  private hear(said: FromDrawer): void {
    this.silent = 0;
    switch (said.is) {
      case "begun":
        this.beat ??= setInterval(this.listenFor, BEAT_MS);
        return;
      case "here":
        return;
      case "drawn":
      case "mistaken":
        this.finish(said);
    }
  }

  /** Once in a while, as long as the worker has a source: has it said anything? */
  private readonly listenFor = (): void => {
    this.silent += BEAT_MS;
    if (this.silent < PATIENCE_MS) {
      this.port?.post({ is: "ping" });
      return;
    }
    if (this.current !== null) this.remember(this.current.wanted.source);
    this.end();
    this.finish(mistaken("slow"));
  };

  private remember(source: string): void {
    this.ended.add(source);
    if (this.ended.size <= REMEMBERED) return;
    // The oldest goes: a set keeps the order in which it was filled.
    for (const oldest of this.ended) {
      this.ended.delete(oldest);
      return;
    }
  }

  /** The worker broke, or never came. The next source gets a new one. */
  private lose(): void {
    this.end();
    this.finish(mistaken("lost"));
  }

  private end(): void {
    this.port?.close();
    this.port = null;
  }

  private finish(answer: Answer): void {
    if (this.beat !== null) clearInterval(this.beat);
    this.beat = null;
    this.silent = 0;
    const job = this.current;
    this.current = null;
    job?.tell(answer);
    this.next();
  }
}
