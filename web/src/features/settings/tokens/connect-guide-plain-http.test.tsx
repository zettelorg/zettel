// @vitest-environment-options { "url": "http://192.168.1.20:8080/" }
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";

import { renderApp } from "@/test/render-app";

import { choose, chooseProgram, path, serve } from "./tokens-setup";

// A server at home, reached by its number in the network and without HTTPS.
it("says that ztl has to be told to accept a server without HTTPS, and why", async () => {
  expect(window.location.origin).toBe("http://192.168.1.20:8080");
  const user = userEvent.setup();
  serve("member");
  renderApp(path);

  await choose(user, "Backup script", "Connect a program…");
  const dialog = await screen.findByRole("dialog");
  await chooseProgram(user, dialog, "Claude Desktop");
  expect(within(dialog).getByLabelText("Sign ztl in")).toHaveValue(
    'ztl login --profile backup-script-a1b2 --server "http://192.168.1.20:8080" --workspace family',
  );
  expect(dialog).toHaveTextContent(
    "This server has no HTTPS, so whoever is on the way can read the token and every page. ztl refuses to sign in to it unless you add --insecure-http to this line.",
  );
});
