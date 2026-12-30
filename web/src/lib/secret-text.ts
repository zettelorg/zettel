/**
 * What was typed into a field for a secret: a password, or the key of a provider. It is no text,
 * so it fits into no draft (`form-draft.ts`) and into nothing else that takes one, and whatever
 * writes it down by mistake writes nothing of it. Only `expose` gives it out, for the request that
 * takes it.
 */
export class SecretText {
  static readonly none = new SecretText("");
  readonly #text: string;

  constructor(text: string) {
    this.#text = text;
  }

  get isEmpty(): boolean {
    return this.#text === "";
  }

  expose(): string {
    return this.#text;
  }

  toString(): string {
    return "[secret]";
  }

  toJSON(): string {
    return this.toString();
  }
}
