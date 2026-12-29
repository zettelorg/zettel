import type * as Library from "mermaid";

import type { Mistake } from "./mistake";
import type { FromDrawer, Wanted } from "./protocol";

/**
 * The library that draws, and the one file that has it. **It runs in the worker (`worker.ts`) and
 * nowhere else:** some sources keep it busy for minutes, and a page whose thread did that would take
 * no press and no key meanwhile. So nothing but the worker imports this file.
 */

let library: Promise<typeof Library> | null = null;

/** The library, fetched for the first diagram. After a failure it is asked for again. */
function load(): Promise<typeof Library> {
  library ??= import("mermaid").catch((error: unknown) => {
    library = null;
    throw error;
  });
  return library;
}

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

type Told = Exclude<Mistake, { is: "slow" }>;

function mistakeOf(error: unknown, { MermaidError }: typeof Library): Told {
  if (!(error instanceof MermaidError) || !OF_THE_SOURCE.has(error.code)) return { is: "lost" };
  const isUnknown = error.code === "UNSUPPORTED_DIAGRAM";
  return { is: "source", words: isUnknown ? UNKNOWN_KIND : inWords(error) };
}

/** Draws a source, or says why there is no picture of it. It never fails. */
export async function answer({ source, variables }: Wanted): Promise<FromDrawer> {
  let mermaid: typeof Library;
  try {
    mermaid = await load();
  } catch {
    return { is: "mistaken", mistake: { is: "lost" } };
  }
  const config = {
    // Not what keeps a source from doing harm: the library writes the same picture without it.
    // That is its own list of what it writes, then `inert.ts`, then that a picture is an image.
    securityLevel: "strict",
    theme: "base",
    themeVariables: variables,
    // The colours themselves, for a picture that stands outside of the page.
    output: { cssVariables: false },
  } as const;
  try {
    const { svg, width, height, diagramType } = await mermaid.default.render("diagram", source, {
      config,
    });
    return { is: "drawn", raw: { svg, width, height, kind: diagramType } };
  } catch (error) {
    return { is: "mistaken", mistake: mistakeOf(error, mermaid) };
  }
}
