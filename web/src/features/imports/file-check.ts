import { limits } from "@/api/limits";

import { bytes } from "./numbers";

/** A file that can be sent, or the sentence that says why not. */
export type FileCheck = { ok: true; file: File } | { ok: false; why: string };

/** How every ZIP begins: with "PK". */
const ZIP_START = [0x50, 0x4b] as const;

async function startsAsZip(file: File): Promise<boolean> {
  const start = new Uint8Array(await file.slice(0, ZIP_START.length).arrayBuffer());
  return ZIP_START.every((byte, at) => start[at] === byte);
}

/**
 * Looks at what somebody chose or dropped before any of it is sent: an upload that the server
 * would refuse at its end is refused here at its beginning. Whether it is an export of Trilium,
 * only the server can say.
 */
export async function checkFiles(files: readonly File[]): Promise<FileCheck> {
  const [file, ...more] = files;
  if (file === undefined) return { ok: false, why: "No file was chosen." };
  if (more.length > 0) {
    return { ok: false, why: "Choose one file: the ZIP that Trilium's export made." };
  }
  if (file.size === 0) {
    return { ok: false, why: `“${file.name}” is empty. Export from Trilium again.` };
  }
  if (file.size > limits.import_bytes) {
    return {
      ok: false,
      why: `“${file.name}” has ${bytes(file.size)}, and one import has at most ${bytes(limits.import_bytes)}. In Trilium, export a part of your notes at a time.`,
    };
  }
  if (!(await startsAsZip(file))) {
    return {
      ok: false,
      why: `“${file.name}” is not a ZIP file. Trilium's export is one file that ends in .zip. Choose that file as it is, without unpacking it.`,
    };
  }
  return { ok: true, file };
}
