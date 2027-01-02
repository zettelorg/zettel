import { FileText, Table2 } from "lucide-react";

import { routeUrl } from "@/api/route";
import type { FileId, PublicBlock, PublicLinkSecret, PublicPage } from "@/api/types";
import type { BlockSources, Playing } from "@/features/blocks";

import { hrefOf, leavingOf } from "./address";

/** The picture of what a block leads to, if it is a link that has one. */
function pictureOf({ content }: PublicBlock): FileId | null {
  if (content.type === "link_preview") return content.shown.picture;
  return content.type === "embed" ? content.picture : null;
}

/** The pictures of what its links lead to, which came with the page: files of this server. */
const linkPictures = ({ blocks }: PublicPage): FileId[] =>
  blocks.flatMap((block) => pictureOf(block) ?? []);

/**
 * What the blocks of a page are drawn with for a visitor: only what came with the page. A linked
 * page has a title and an address if the link shows it, a file can be fetched if the text has it,
 * and a person is a name. Nothing is asked of the server to draw the text.
 */
export function sourcesOf(
  secret: PublicLinkSecret,
  shown: PublicPage,
  playing: Playing,
): BlockSources {
  const linked = new Map(shown.linked.map((page) => [page.page_id, page]));
  const files = new Set([...shown.files.map(({ id }) => id), ...linkPictures(shown)]);
  const kinds = new Map(shown.files.map(({ id, kind }) => [id, kind]));
  const { page_id } = shown.page;
  return {
    page: (id) => {
      const found = linked.get(id);
      if (found === undefined) return null;
      const { title, icon, kind } = found;
      return {
        title,
        icon,
        sign: kind === "database" ? Table2 : FileText,
        href: hrefOf(secret, id),
      };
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
    playing,
  };
}
