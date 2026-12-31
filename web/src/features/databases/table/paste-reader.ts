import { errorMessage } from "@/api/errors";
import { wasRefused } from "@/api/outcome";
import type { Property, WorkspaceId } from "@/api/types";
import { sayValue } from "@/api/values";
import {
  type Known,
  makeOption,
  plainText,
  type Read,
  readTitle,
  readValue,
} from "@/features/properties";

import type { Column } from "../columns";
import type { NewRow, NewRowPlace } from "../desk";

/** One cell of what was pasted, with the column that it goes into. */
export interface PastedCell {
  column: Column;
  text: string;
}

/**
 * Reads what goes into cells, and makes the options first that there are not yet. What cannot go in is a problem of that
 * cell alone, and is said at the end.
 */
export class PasteReader {
  readonly #workspace: WorkspaceId;
  readonly #known: Known;
  /** The columns with the options that were made meanwhile. */
  readonly #properties = new Map<string, Property>();
  /** Why an option could not be made: it is asked for once, however many cells name it. */
  readonly #refused = new Map<string, string>();
  readonly problems: string[] = [];

  constructor(workspace: WorkspaceId, known: Known) {
    this.#workspace = workspace;
    this.#known = known;
  }

  /** The value, or `undefined` with a word about it for a text that is none. */
  async value(column: Column, text: string) {
    const read = await this.#read(column, text);
    if (read.is === "value" && column.property === null && read.value === null) {
      this.problems.push("A row keeps its name: an empty one does not go over it.");
      return undefined;
    }
    if (read.is === "value") return read.value;
    this.problems.push(read.is === "wrong" ? read.why : `“${text}” is no option.`);
    return undefined;
  }

  /** A row that is made of some cells, with what its place gives it anyway. `null`: there is nothing in any of them. */
  async newRow(
    place: NewRowPlace,
    cells: readonly PastedCell[],
  ): Promise<Omit<NewRow, "sheet"> | null> {
    const filled = cells.filter(({ text }) => text.trim() !== "");
    if (filled.length === 0) return null;
    const said = { ...place.said };
    const values = [...place.values];
    let title = "";
    for (const { column, text } of filled) {
      const { property } = column;
      const value = await this.value(column, text);
      if (value == null) continue;
      if (property === null) title = plainText(value);
      else {
        said[property.id] = sayValue(value);
        values.push({ property_id: property.id, name: property.name, value });
      }
    }
    return { title, place: { ...place, said, values }, cells: filled.length };
  }

  async #read(column: Column, text: string): Promise<Read> {
    if (column.property === null) return readTitle(text);
    const property = this.#properties.get(column.id) ?? column.property;
    const read = readValue(text, property, this.#known);
    if (read.is !== "new_options") return read;
    for (const name of read.names) {
      const why = await this.#make(property, name);
      if (why !== null) return { is: "wrong", why };
    }
    return readValue(text, this.#properties.get(column.id) ?? property, this.#known);
  }

  /** Makes an option. Resolves with why it could not be. */
  async #make({ id, ...property }: Property, name: string): Promise<string | null> {
    const key = `${id}:${name}`;
    const refused = this.#refused.get(key);
    if (refused !== undefined) return refused;
    try {
      const made = await makeOption(this.#workspace, id, name);
      const now = this.#properties.get(id) ?? { id, ...property };
      this.#properties.set(id, { ...now, options: [...(now.options ?? []), made] });
      return null;
    } catch (error) {
      const because = wasRefused(error) ? errorMessage(error) : "The server did not answer.";
      const why = `The option “${name}” could not be made. ${because}`;
      this.#refused.set(key, why);
      return why;
    }
  }
}
