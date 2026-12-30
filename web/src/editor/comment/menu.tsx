import type { AnyExtension } from "@tiptap/core";

import { Layer } from "../ui/layer";
import type { PageDirectory } from "../ui/pages/directory";
import { pageSources } from "../ui/pages/source";
import { type Source, Suggest } from "../ui/suggest/suggest";
import { SuggestMenu } from "../ui/suggest/SuggestMenu";

/**
 * The menus that open while a comment is typed, which are those of the text of a page: "[[" and
 * "@" offer the pages of the workspace. A menu of people belongs here too, as one more source.
 */
export function suggestions(pages: PageDirectory | null): AnyExtension[] {
  const sources: readonly Source[] = pages === null ? [] : pageSources(pages);
  if (sources.length === 0) return [];
  return [
    Suggest.configure({ sources }),
    Layer.configure({
      parts: [
        {
          name: "suggest",
          Part: ({ editor }) => <SuggestMenu editor={editor} sources={sources} />,
        },
      ],
    }),
  ];
}
