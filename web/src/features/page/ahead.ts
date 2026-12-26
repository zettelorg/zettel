import type { QueryClient } from "@tanstack/react-query";

import type { Me } from "@/api/types";
import { prefetchBody } from "@/editor";
import { pageQuery } from "@/features/sharing";
import { pageIdOf } from "@/features/tree";

const unseen = () => undefined;

/**
 * Asks for a page and its text ahead of its screen: when a navigation to it starts, and when somebody points
 * at a link to it. The screen asks with the same question, and so finds the answer, or joins the
 * request that is on its way. Whatever fails is said by the screen, which asks again.
 *
 * The route calls it from its loader. It is here, and not with the routes, because the first
 * screen of the app must not load what only a page needs.
 */
export function askForPage(client: QueryClient, me: Me, slug: string, ref: string): void {
  const workspace = me.workspaces.find((one) => one.slug === slug);
  const page = pageIdOf(ref);
  if (workspace === undefined || page === null) return;
  void client.query(pageQuery(workspace.id, page)).catch(unseen);
  // The text is asked for at the same moment: its socket opens and catches up, so that a click
  // finds it there. A page that nobody opens after all is closed again a little later.
  prefetchBody(workspace.id, page);
}
