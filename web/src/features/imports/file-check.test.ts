import { describe, expect, it } from "vitest";

import { checkFiles } from "./file-check";

const zip = (name = "notes.zip") =>
  new File([new Uint8Array([0x50, 0x4b, 0x03, 0x04, 1, 2])], name);

describe("a file before it is uploaded", () => {
  it("is taken when it begins as every ZIP does, whatever it is called", async () => {
    const file = zip();
    expect(await checkFiles([file])).toEqual({ ok: true, file });
    expect((await checkFiles([zip("export")])).ok).toBe(true);
  });

  it("is refused at once when it is no ZIP, before two gigabytes are sent for nothing", async () => {
    const pdf = new File(["%PDF-1.7"], "notes.zip");
    expect(await checkFiles([pdf])).toEqual({
      ok: false,
      why: "“notes.zip” is not a ZIP file. Trilium's export is one file that ends in .zip. Choose that file as it is, without unpacking it.",
    });
  });

  it("is refused when it is larger than a server takes, with the limit", async () => {
    const huge = zip();
    Object.defineProperty(huge, "size", { value: 2 ** 33 + 2 ** 32 });
    expect(await checkFiles([huge])).toEqual({
      ok: false,
      why: "“notes.zip” has 12.8 GB, and one import has at most 8.5 GB. In Trilium, export a part of your notes at a time.",
    });
  });

  it("is refused when it is empty", async () => {
    expect(await checkFiles([new File([], "notes.zip")])).toEqual({
      ok: false,
      why: "“notes.zip” is empty. Export from Trilium again.",
    });
  });

  it("has to be one file", async () => {
    expect(await checkFiles([zip("a.zip"), zip("b.zip")])).toEqual({
      ok: false,
      why: "Choose one file: the ZIP that Trilium's export made.",
    });
    expect(await checkFiles([])).toEqual({ ok: false, why: "No file was chosen." });
  });
});
