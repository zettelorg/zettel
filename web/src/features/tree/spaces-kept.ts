import type { Space } from "@/api/types";

/**
 * The spaces the reader can open, as the tree's store keeps them. They are asked for with the
 * tree and by themselves, and of two answers the one to the later question is believed.
 */
export class SpacesKept {
  readonly #ask: () => Promise<readonly Space[]>;
  readonly #tell: (spaces: readonly Space[]) => void;
  #spaces: readonly Space[] = [];
  #known = false;
  /** How many times they were asked for. Only the answer to the last question is believed. */
  #asked = 0;

  /** `tell` hears the spaces whenever the server has said them anew. */
  constructor(ask: () => Promise<readonly Space[]>, tell: (spaces: readonly Space[]) => void) {
    this.#ask = ask;
    this.#tell = tell;
  }

  get list(): readonly Space[] {
    return this.#spaces;
  }

  /** Whether there are spaces to show, from the server or from what was saved. */
  get known(): boolean {
    return this.#known;
  }

  /** Spaces that were saved earlier, until the server has answered. `false`: nothing new in them. */
  seed(spaces: readonly Space[] | undefined): boolean {
    if (this.#known || spaces === undefined) return false;
    this.#spaces = spaces;
    this.#known = true;
    return true;
  }

  /** Whatever is on its way is not believed any more. */
  forgetQuestions(): void {
    this.#asked += 1;
  }

  /** The spaces, or `null` when they were asked for again before this answer came. */
  async read(): Promise<readonly Space[] | null> {
    this.#asked += 1;
    const asked = this.#asked;
    const spaces = await this.#ask();
    return asked === this.#asked ? spaces : null;
  }

  /** Asks for them and shows the answer. `false` when they were asked for again before it came. */
  async readAgain(): Promise<boolean> {
    const spaces = await this.read();
    if (spaces !== null) this.show(spaces);
    return spaces !== null;
  }

  show(spaces: readonly Space[]): void {
    this.#spaces = spaces;
    this.#known = true;
    this.#tell(spaces);
  }
}
