import { describe, expect, it } from "vitest";

import { showMore } from "./more-rows";

const came = { isError: false };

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
      return Promise.resolve(came);
    });
    await frame();
    expect(list.querySelector("a[href='/b']")).toHaveFocus();
    list.remove();
  });

  it("puts it on the row itself when the row leads nowhere", async () => {
    const list = listOf("<li>One</li>");
    await showMore(list, () => {
      list.insertAdjacentHTML("beforeend", '<li tabindex="-1">Two</li>');
      return Promise.resolve(came);
    });
    await frame();
    expect(list.children[1]).toHaveFocus();
    list.remove();
  });

  it("leaves the focus alone when nothing came", async () => {
    const list = listOf('<li><a href="/a">A</a></li>');
    const link = list.querySelector("a");
    link?.focus();
    await showMore(list, () => Promise.resolve(came));
    await frame();
    expect(document.activeElement).toBe(link);
    list.remove();
  });

  it("waits for a row that is drawn long after the answer, when the button is gone already", async () => {
    const list = listOf('<li><a href="/a">A</a></li>');
    const button = document.createElement("button");
    list.after(button);
    button.focus();
    await showMore(list, () => Promise.resolve(came));
    button.remove();
    await frame();
    await frame();
    expect(document.body).toHaveFocus();
    list.insertAdjacentHTML("beforeend", '<li><a href="/b">B</a></li>');
    await frame();
    expect(list.querySelector("a[href='/b']")).toHaveFocus();
    list.remove();
  });

  it("leaves the focus to somebody who has gone on meanwhile", async () => {
    const list = listOf('<li><a href="/a">A</a></li>');
    await showMore(list, () => Promise.resolve(came));
    const link = list.querySelector("a");
    link?.focus();
    list.insertAdjacentHTML("beforeend", '<li><a href="/b">B</a></li>');
    await frame();
    expect(link).toHaveFocus();
    list.remove();
  });

  it("expects no row any more when none could be loaded", async () => {
    const list = listOf('<li><a href="/a">A</a></li>');
    await showMore(list, () => Promise.resolve({ isError: true }));
    list.insertAdjacentHTML("beforeend", '<li><a href="/b">B</a></li>');
    await frame();
    expect(document.body).toHaveFocus();
    list.remove();
  });
});
