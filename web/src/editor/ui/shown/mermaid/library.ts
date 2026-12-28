import type * as Library from "mermaid";

let library: Promise<typeof Library> | null = null;

/** The library, fetched when a page first has a diagram. After a failure it is asked for again. */
export function load(): Promise<typeof Library> {
  library ??= import("mermaid").catch((error: unknown) => {
    library = null;
    throw error;
  });
  return library;
}

/** Why there is no picture of a source. */
export type Mistake =
  /** Somebody has to change the source. */
  | { is: "source"; words: string }
  /** What draws it could not be fetched. */
  | { is: "lost" };

const UNKNOWN_KIND =
  "The first line does not name a kind of diagram, such as “flowchart LR” or “sequenceDiagram”.";

/** The library's own words, with quotes for the signs that Markdown has for code. */
const inWords = ({ shortMessage, line, diagnostics }: Library.MermaidError): string => {
  const words = shortMessage.replaceAll(/`([^`]*)`/g, "“$1”");
  // One that is about the whole, such as its size, has no place in it.
  return diagnostics.length === 0 ? words : `Line ${line}: ${words}`;
};

/** The codes of what is wrong with a source and not with us. */
const OF_THE_SOURCE = new Set<string>(["SYNTAX", "SEMANTIC", "LIMIT", "UNSUPPORTED_DIAGRAM"]);

export const mistakeOf = (error: unknown): Promise<Mistake> =>
  load().then(
    ({ MermaidError }): Mistake => {
      if (!(error instanceof MermaidError) || !OF_THE_SOURCE.has(error.code)) return { is: "lost" };
      const isUnknown = error.code === "UNSUPPORTED_DIAGRAM";
      return { is: "source", words: isUnknown ? UNKNOWN_KIND : inWords(error) };
    },
    (): Mistake => ({ is: "lost" }),
  );
