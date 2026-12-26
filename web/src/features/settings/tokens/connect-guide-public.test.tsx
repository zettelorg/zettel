// @vitest-environment-options { "url": "https://notes.example.org/" }
import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";

import { renderApp } from "@/test/render-app";

import {
  backup,
  choose,
  chooseProgram,
  chooseWhere,
  EVERYWHERE,
  openForm,
  path,
  secret,
  serve,
  W,
} from "./tokens-setup";

const WHICH = "Which program do you want to connect?";

// A server that the internet reaches, as claude.ai needs it.
it("tells claude.ai the address, and the token alone as its key", async () => {
  const user = userEvent.setup();
  serve("member", { [`POST ${W}/tokens`]: () => ({ token: backup, secret }) });
  renderApp(path);
  const form = await openForm(user);
  await user.type(within(form).getByLabelText("Name"), "Backup script");
  await chooseWhere(user, form, EVERYWHERE);
  await user.click(within(form).getByRole("button", { name: "Create token" }));
  const dialog = await screen.findByRole("dialog", { name: "Copy your new token" });
  const guide = within(dialog).getByRole("region", { name: "Connect a program" });
  await chooseProgram(user, guide, "claude.ai");

  const steps = within(guide).getAllByRole("listitem");
  expect(steps.map((step) => within(step).getAllByRole("paragraph")[0]?.textContent)).toEqual([
    "On claude.ai, open Settings, then Connectors, and choose “Add custom connector”.",
    "Give it a name, and paste this as its address.",
    "Choose “API key”, and paste the token as the key.",
    "Add the connector.",
  ]);
  expect(within(guide).getByLabelText("Address")).toHaveValue(
    "https://notes.example.org/api/mcp?tools=all",
  );
  // claude.ai writes "Authorization: Bearer" itself: a header pasted as the key is refused.
  expect(guide).toHaveTextContent(
    "The token alone, the one from the field above, with nothing before it. Have it sent as “Authorization: Bearer”: claude.ai writes those words itself.",
  );
  expect(within(guide).queryByLabelText("Header")).not.toBeInTheDocument();
  expect(within(guide).getAllByRole("textbox")).toHaveLength(1);
  expect(guide).toHaveTextContent(
    "These settings cannot be changed afterwards: to correct one, remove the connector and add it again.",
  );
  expect(
    within(guide).getByRole("link", { name: "Open the connectors of claude.ai" }),
  ).toHaveAttribute("href", "https://claude.ai/settings/connectors");
  // Nothing says that it cannot be reached.
  expect(within(guide).queryByRole("note")).not.toBeInTheDocument();
});

it("says to a service on the internet nothing about not reaching this server", async () => {
  const user = userEvent.setup();
  serve("member");
  renderApp(path);
  await choose(user, "Backup script", "Connect a program…");
  const dialog = await screen.findByRole("dialog");
  await chooseProgram(user, dialog, "Another program or service");
  expect(within(dialog).getByLabelText("Address")).toHaveValue("https://notes.example.org/api/mcp");
  expect(dialog).not.toHaveTextContent("cannot reach");
  expect(within(dialog).getByRole("combobox", { name: WHICH })).toHaveTextContent(
    "Another program or service",
  );
});
