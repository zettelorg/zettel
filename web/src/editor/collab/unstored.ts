/**
 * Things that this client has done, until they are stored: only so long can others do something without
 * knowing of them. Whoever has this says how many changes there have been.
 */
export class Unstored<T> {
  private readonly count: () => number;
  private all: { item: T; before: number }[] = [];

  /** `count`: how many changes of this client the document has reported so far. */
  constructor(count: () => number) {
    this.count = count;
  }

  /** It belongs to the change that is being made. */
  add(item: T): void {
    this.all.push({ item, before: this.count() });
  }

  get items(): T[] {
    return this.all.map(({ item }) => item);
  }

  keep(isNeeded: (item: T) => boolean): void {
    this.all = this.all.filter(({ item }) => isNeeded(item));
  }

  /** The first so many changes are stored. */
  forget(stored: number): void {
    this.all = this.all.filter(({ before }) => before >= stored);
  }
}
