import { describe, expect, it } from "vitest";

import { Words } from "./words.ts";

const HOSTILE =
  '<b>bold</b> <a href="file:///etc/passwd">a link</a> <img src="smb://host/share/x.png"> &lt;';

describe("the words of a notification", () => {
  it("are no markup for the service that shows them on Linux", () => {
    const words = Words.forSystem({ title: "Ana & <Ben>", body: HOSTILE }, "linux");
    expect(words.body).toBe(
      '&lt;b&gt;bold&lt;/b&gt; &lt;a href="file:///etc/passwd"&gt;a link&lt;/a&gt; &lt;img src="smb://host/share/x.png"&gt; &amp;lt;',
    );
    expect(words.body).not.toMatch(/[<>]/);
    expect(words.body).not.toMatch(/&(?!amp;|lt;|gt;)/);
    // The title is the summary, which such a service takes as text.
    expect(words.title).toBe("Ana & <Ben>");
  });

  it.each<NodeJS.Platform>(["darwin", "win32"])("are text as they are on %s", (platform) => {
    const words = Words.forSystem({ title: "Ana & <Ben>", body: HOSTILE }, platform);
    expect(words).toMatchObject({ title: "Ana & <Ben>", body: HOSTILE });
  });

  it("stay what they were where nothing in them begins markup", () => {
    const words = Words.forSystem(
      { title: "A page", body: 'Ana wrote: "2 + 2 = 4"\nsecond line' },
      "linux",
    );
    expect(words.body).toBe('Ana wrote: "2 + 2 = 4"\nsecond line');
  });
});
