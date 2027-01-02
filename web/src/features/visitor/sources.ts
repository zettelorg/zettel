import { routeUrl } from "@/api/route";
import type { FileId, PublicLinkSecret, PublicPage } from "@/api/types";
import type { BlockSources } from "@/features/blocks";

import { hrefOf, leavingOf } from "./address";

/** The pictures of what its links lead to, which came with the page: files of this server. */
function previewPictures({ blocks }: PublicPage): FileId[] {
  return blocks.flatMap(({ content }) => {
    const picture = content.type === "link_preview" ? content.shown.picture : null;
    return picture ? [picture] : [];
  });
}

/**
 * What the blocks of a page are drawn with for a visitor: only what came with the page. A linked
 * page has a title and an address if the link shows it, a file can be fetched if the text has it,
 * and a person is a name. Nothing is asked of the server to draw the text.
 */
export function sourcesOf(secret: PublicLinkSecret, shown: PublicPage): BlockSources {
  const linked = new Map(shown.linked.map((page) => [page.page_id, page]));
  const files = new Set([...shown.files.map(({ id }) => id), ...previewPictures(shown)]);
  const kinds = new Map(shown.files.map(({ id, kind }) => [id, kind]));
  const { page_id } = shown.page;
  return {
    page: (id) => {
      const found = linked.get(id);
      return found === undefined
        ? null
        : { title: found.title, icon: found.icon, href: hrefOf(secret, id) };
    },
    // A visitor is told of no account.
    person: () => null,
    mentioned: (place) => shown.people[place] ?? null,
    file: (file_id, disposition) =>
      files.has(file_id)
        ? routeUrl("GET /api/shared/{secret}/pages/{page_id}/files/{file_id}", {
            path: { secret, page_id, file_id },
            query: { disposition },
          }).url
        : null,
    kind: (id) => kinds.get(id) ?? null,
    leaving: (href) => leavingOf(href, window.location.origin),
  };
}
