import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import type { InvitePreview, InviteViewer, SessionState } from "@/api/types";
import { testId, testSlug, testTime } from "@/test/ids";
import { aWorkspace } from "@/test/people";
import { renderApp } from "@/test/render-app";

/** What the tests of the invite page share: an invite to "Work", and the page opened by its link. */

export const token = "1f".repeat(32);
export const anonymous = (): SessionState => ({ state: "anonymous" });
export const work = aWorkspace({
  id: testId("WorkspaceId", 2),
  name: "Work",
  slug: testSlug("work"),
});

export function anInvite(
  viewer: InviteViewer,
  changes: Partial<InvitePreview> = {},
): InvitePreview {
  return {
    workspace_name: "Work",
    role: "member",
    invited_by: "Bob",
    expires_at: testTime("2027-01-03T12:00:00Z"),
    viewer,
    ...changes,
  };
}

export const toAnyone = () => anInvite({ viewer: "anonymous" });
export const toAna = () => anInvite({ viewer: "signed_in", display_name: "Ana" });

/** Opens the page and waits until it shows what came of the link. */
export async function open(path = `/invite#${token}`) {
  const app = renderApp(path);
  await screen.findByRole("heading", { level: 1, name: /^(?!Join a workspace)/ });
  return { ...app, user: userEvent.setup() };
}

export async function fillIn(user: ReturnType<typeof userEvent.setup>) {
  // The form comes once the server has said which ways in it has.
  await user.type(await screen.findByLabelText("Your name"), "Cy");
  await user.type(screen.getByLabelText("Email address"), "cy@example.org");
  await user.type(screen.getByLabelText("Password"), "correct horse battery");
}

export const createButton = () => screen.getByRole("button", { name: "Create account and join" });
export const heading = () => screen.getByRole("heading", { level: 1 });
