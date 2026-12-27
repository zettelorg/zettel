import { describe, expect, it } from "vitest";

import { showMore } from "./more-rows";

const frame = () => new Promise((resolve) => requestAnimationFrame(resolve));

function listOf(...rows: string[]): HTMLUListElement {
  const list = document.createElement("ul");
  list.innerHTML = rows.join("");
  document.body.append(list);
  return list;
}

describe("more rows of a list", () => {
  it("puts the focus on what the first new row leads to", async () => {
    const list = listOf('<li><a href="/a">A</a></li>');
    await showMore(list, () => {
      list.insertAdjacentHTML(
        "beforeend",
        '<li><a href="/b">B</a></li><li><a href="/c">C</a></li>',
      );
      return Promise.resolve();
    });
    await frame();
    expect(document.activeElement).toHaveTextContent("B");
    list.remove();
  });

  it("puts it on the row itself when the row leads nowhere", async () => {
    const list = listOf("<li>One</li>");
    await showMore(list, () => {
      list.insertAdjacentHTML("beforeend", '<li tabindex="-1">Two</li>');
      return Promise.resolve();
    });
    await frame();
    expect(document.activeElement).toHaveTextContent("Two");
    list.remove();
  });

  it("leaves the focus alone when nothing came", async () => {
    const list = listOf('<li><a href="/a">A</a></li>');
    const link = list.querySelector("a");
    link?.focus();
    await showMore(list, () => Promise.resolve());
    await frame();
    expect(document.activeElement).toBe(link);
    list.remove();
  });
});
