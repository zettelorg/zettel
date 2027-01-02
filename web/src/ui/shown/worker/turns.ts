import type { FromWorker, Port } from "./port";

/** How often a worker that has work is asked whether it is there. */
export const BEAT_MS = 1_000;

/** How many pieces of work that were ended are known again, so that none of them is done a second time. */
const REMEMBERED = 50;

/**
 * What comes of a piece of work: what the worker made of it, or that there is nothing: the worker
 * could not be had (`lost`), or was busy with it for too long and was ended (`slow`).
 */
export type Told<Done> = { is: "done"; done: Done } | { is: "lost" } | { is: "slow" };

interface Job<Wanted, Done> {
  wanted: Wanted;
  tell: (told: Told<Done>) => void;
}

export interface Asking<Done> {
  answer: Promise<Told<Done>>;
  /** Takes the question back while it waits its turn. One that the worker has is finished. */
  drop: () => void;
}

export interface Line<Wanted, Done> {
  /** Starts a worker. It throws where there are none. */
  spawn: () => Port<Wanted, Done>;
  /** What makes two pieces of work the same one. */
  keyOf: (wanted: Wanted) => string;
  /** How long a worker may answer nothing while it has a piece of work, before it is ended. */
  patience: number;
}

/**
 * The door to a worker that does what a stranger's text asks for, and the only way to one. **No
 * such text keeps the page's thread:** the page posts the work here and gets an answer, and what is
 * slow runs in the worker. One piece of work at a time, the others wait their turn. A worker that
 * waits for a file answers when it is asked whether it is there, so only time in which it was busy
 * counts, and a slow connection never uses the patience up. A worker that is busy with one piece for
 * longer than that is ended, the next piece gets a new one, and the piece that was ended is not done
 * again: whoever asks for it is told at once that it takes too long, until somebody says to try it again (`forgive`).
 */
export class Turns<Wanted, Done> {
  private readonly line: Line<Wanted, Done>;
  private readonly waiting: Job<Wanted, Done>[] = [];
  private readonly ended = new Set<string>();
  private current: Job<Wanted, Done> | null = null;
  private port: Port<Wanted, Done> | null = null;
  private beat: ReturnType<typeof setInterval> | null = null;
  private silent = 0;

  constructor(line: Line<Wanted, Done>) {
    this.line = line;
  }

  ask(wanted: Wanted): Asking<Done> {
    let job: Job<Wanted, Done> | null = null;
    const answer = new Promise<Told<Done>>((tell) => {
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

  /** Somebody wants a piece that was ended to be tried once more: the next time it is asked for, it is done. */
  forgive(wanted: Wanted): void {
    this.ended.delete(this.line.keyOf(wanted));
  }

  /** Gives the worker the next piece of work, if it has none. */
  private next(): void {
    while (this.current === null) {
      const job = this.waiting.shift();
      if (job === undefined) return;
      if (this.ended.has(this.line.keyOf(job.wanted))) job.tell({ is: "slow" });
      else this.give(job);
    }
  }

  private give(job: Job<Wanted, Done>): void {
    this.current = job;
    try {
      this.port ??= this.open();
      this.port.post({ is: "work", wanted: job.wanted });
    } catch {
      // Where there are no workers there is nothing to show for the work.
      this.lose();
    }
  }

  private open(): Port<Wanted, Done> {
    const port = this.line.spawn();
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

  private hear(said: FromWorker<Done>): void {
    this.silent = 0;
    switch (said.is) {
      case "begun":
        this.beat ??= setInterval(this.listenFor, BEAT_MS);
        return;
      case "here":
        return;
      case "done":
        this.finish(said);
    }
  }

  /** Once in a while, as long as the worker has work: has it said anything? */
  private readonly listenFor = (): void => {
    this.silent += BEAT_MS;
    if (this.silent < this.line.patience) {
      this.port?.post({ is: "ping" });
      return;
    }
    if (this.current !== null) this.remember(this.line.keyOf(this.current.wanted));
    this.end();
    this.finish({ is: "slow" });
  };

  private remember(key: string): void {
    this.ended.add(key);
    if (this.ended.size <= REMEMBERED) return;
    // The oldest goes: a set keeps the order in which it was filled.
    for (const oldest of this.ended) {
      this.ended.delete(oldest);
      return;
    }
  }

  /** The worker broke, or never came. The next piece of work gets a new one. */
  private lose(): void {
    this.end();
    this.finish({ is: "lost" });
  }

  private end(): void {
    this.port?.close();
    this.port = null;
  }

  private finish(told: Told<Done>): void {
    if (this.beat !== null) clearInterval(this.beat);
    this.beat = null;
    this.silent = 0;
    const job = this.current;
    this.current = null;
    job?.tell(told);
    this.next();
  }
}
