import type { WireLimits } from "./types";

/**
 * The limits of the server that the UI has to know, as values. The numbers are in the generated type, so
 * `tsc` fails on one that is wrong or missing here.
 */
export const limits = {
  doc_schema_version: 1,
  max_indent: 32,
  update_bytes: 8_388_608,
  document_bytes: 16_777_216,
  body_request_bytes: 8_388_608,
  file_name_chars: 255,
  link_chars: 2048,
  tag_name_chars: 100,
} as const satisfies WireLimits;
