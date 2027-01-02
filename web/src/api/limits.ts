import type { AssistantLimits } from "./assistant-limits";
import type { WireLimits } from "./types";

/**
 * The limits of the server that the UI has to know, as values. The numbers are in the generated type, so
 * `tsc` fails on one that is wrong or missing here. Those of the assistant are in `assistant-limits.ts`.
 */
export const limits = {
  doc_schema_version: 7,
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
  search_named: 20,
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
  property_name_chars: 100,
  workspace_properties: 500,
  property_options: 500,
  database_columns: 100,
  database_views: 50,
  cell_chars: 2_000,
  cell_things: 100,
  formula_chars: 5_000,
  filter_tests: 50,
  view_sorts: 3,
  row_changes: 100,
  public_links_per_page: 20,
  public_link_name_chars: 100,
  several_pages: 100,
} as const satisfies Omit<WireLimits, keyof AssistantLimits>;
