import { parseText } from "@/api/boundary";
import { invitePreviewQuery } from "@/api/invite-preview";
import { signInMethodsQuery } from "@/api/sign-in-methods";
import { heldLinkFragment, linkPaths } from "@/lib/link-fragment";

import { diskOwner } from "./erase";
import { queryClient } from "./query-client";

/** The chunks a first screen can need. Each is loaded when one of its screens is first shown. */
export interface EarlyCode {
  auth: () => Promise<unknown>;
  shell: () => Promise<unknown>;
  tree: () => Promise<unknown>;
  page: () => Promise<unknown>;
  /** The quick switcher, which is over every screen of a workspace. */
  finder: () => Promise<unknown>;
  /** The quick note, which stands without the shell. */
  capture: () => Promise<unknown>;
}

const entrance = ["/login", ...linkPaths];
const withoutSignIn = ["/setup", "/reset"];
/** The quick note: `/capture`. */
const isCapture = /^\/capture\/?$/;
/** The address of a page: `/w/$slug/p/$pageRef`. */
const isPage = /^\/w\/[^/]+\/p\//;

/** For what is asked ahead of time: whoever needs the answer asks again, and shows a failure. */
const unseen = () => undefined;

/**
 * What the first screen needs is asked for next to the question of who is signed in, so that
 * nobody waits for one thing after another. Nothing here is waited for, and what fails is
 * reported by whoever needs it.
 *
 * - The code: the entrance for its own addresses and for a browser that belongs to nobody, which
 *   is about to be sent there; the quick note for its own address, and nothing of the shell with
 *   it; else the shell, and with it the tree of pages for an address in a workspace with the
 *   quick switcher, and the page screen for the address of a page. The sign-in page loads none
 *   of them.
 * - The ways to sign in, for a browser that belongs to nobody: whatever address it opens, the
 *   start page first of all, it nearly always ends at the sign-in page. Setting the server up and
 *   choosing a new password offer no sign-in.
 * - What an invite offers, as soon as its token is taken from the address. It is asked as whom
 *   the browser belongs to, which is who the session will most likely name.
 */
export function askEarly(pathname: string, code: EarlyCode): void {
  const { auth, shell, tree, page, finder, capture } = code;
  const owner = diskOwner();
  const signedIn = isCapture.test(pathname) ? capture : shell;
  const first = owner === null || entrance.includes(pathname) ? auth : signedIn;
  void first().catch(unseen);
  if (first === shell && pathname.startsWith("/w/")) {
    void tree().catch(unseen);
    void finder().catch(unseen);
  }
  if (first === shell && isPage.test(pathname)) void page().catch(unseen);
  if (owner === null && !withoutSignIn.includes(pathname)) {
    void queryClient.query(signInMethodsQuery).catch(unseen);
  }
  if (pathname !== "/invite") return;
  const link = heldLinkFragment("/invite");
  const token = parseText("InviteToken", link?.text);
  if (link !== null && token !== null) {
    void queryClient.query(invitePreviewQuery(token, link.serial, owner)).catch(unseen);
  }
}
