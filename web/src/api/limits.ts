import type { WireLimits } from "./types";

/**
 * The limits of the server that the UI has to know, as values. The numbers are in the generated type, so
 * `tsc` fails on one that is wrong or missing here.
 */
export const limits = {
  doc_schema_version: 4,
  max_indent: 32,
  update_bytes: 8_388_608,
  document_bytes: 16_777_216,
  page_blocks: 20_000,
  body_request_bytes: 8_388_608,
  import_bytes: 8_589_934_592,
  file_name_chars: 255,
  link_chars: 2048,
  tag_name_chars: 100,
  other_names: 10,
  other_name_chars: 200,
  search_text_chars: 500,
  search_filters: 20,
  id_chars: 200,
  id_alphabet: "-.0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz",
  comment_range_units: 5_000,
  comment_range_texts: 100,
  comment_overlap: 20,
  comment_chars: 2_000,
  comment_bytes: 16_384,
  comment_people: 20,
  thread_comments: 100,
  page_threads: 2_000,
  quote_chars: 200,
  public_links_per_page: 20,
  public_link_name_chars: 100,
  trash_pages: 100,
  assistant_answer_chars: 200_000,
  assistant_part_turns: 20,
  assistant_part_chars: 200_000,
} as const satisfies WireLimits;
