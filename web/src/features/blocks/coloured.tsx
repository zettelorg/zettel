import { type ReactNode, useEffect, useMemo, useState } from "react";

import { readBy, tokenClass } from "@/ui/shown/code/read";
import type { Token, Tokenize } from "@/ui/shown/code/tokens";

import { CodeLeaf, type LeafProps } from "./leaves";

/** What reads code, once it has come: the next block of code is coloured at once. */
let here: Tokenize | null = null;

/**
 * The editor's own reader of code, with its grammars and the colours of its pieces. It is a file of
 * its own, which only a text with code in a language that it knows asks for.
 */
async function reader(): Promise<Tokenize> {
  here = (await import("@/ui/shown/code/tokenizer")).tokenize;
  return here;
}

function useReader(isWanted: boolean): Tokenize | null {
  const [tokenize, setTokenize] = useState(() => here);
  useEffect(() => {
    if (!isWanted || tokenize !== null) return undefined;
    let isOver = false;
    const keep = (come: Tokenize) => {
      if (!isOver) setTokenize(() => come);
    };
    // Without it, as when the connection is gone, code stays plain and whole.
    reader().then(keep, () => undefined);
    return () => {
      isOver = true;
    };
  }, [isWanted, tokenize]);
  return tokenize;
}

/** The code with each of its pieces in an element of its kind. Nothing of it is ever read as markup. */
function pieces(code: string, tokens: readonly Token[]): ReactNode[] {
  const drawn: ReactNode[] = [];
  let at = 0;
  for (const { from, to, kind } of tokens) {
    if (from > at) drawn.push(code.slice(at, from));
    drawn.push(
      <span key={from} className={tokenClass(kind)}>
        {code.slice(from, to)}
      </span>,
    );
    at = to;
  }
  if (at < code.length) drawn.push(code.slice(at));
  return drawn;
}

/**
 * Code in the colours that the editor draws it in, by the same reader and the same rule for what
 * is read at all. Code that is not read, and all code until the reader has come, is as it was typed.
 */
function useColoured(language: string | null, code: string): ReactNode {
  const grammar = readBy(language, code.length);
  const tokenize = useReader(grammar !== null);
  return useMemo(
    () => (grammar === null || tokenize === null ? code : pieces(code, tokenize(grammar, code))),
    [grammar, tokenize, code],
  );
}

/** Code as it was typed, in the colours that the editor gives it. */
export function Coloured({ content, sources }: LeafProps<"code">) {
  const code = useColoured(content.language, content.text);
  return <CodeLeaf content={content} sources={sources} code={code} />;
}
