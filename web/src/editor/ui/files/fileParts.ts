/**
 * Everything of pictures and files that is fetched when a page first has one, or when somebody adds
 * one. Only `lazy.ts` asks for this file. Whatever else imported it, or one of the files behind it,
 * would put it back into the file of the editor itself.
 */
import "./files.css";

export { copyPasted, followCopied, readCopiedFrom, readSources } from "../paste/files";
export { pageFilesOf } from "./context";
export { nameDuplicates } from "./duplicated";
export { FileBlock } from "./FileBlock";
export { ImageBlock } from "./ImageBlock";
export { insertFiles, pickFiles } from "./insert";
export { attend } from "./keyboard";
export { passOn } from "./record";
export { uploadsOf } from "./uploads";
