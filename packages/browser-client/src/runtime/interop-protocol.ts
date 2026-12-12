import type { FieldProjection, FieldTarget, OccurrenceProjection, OpenedProjection, OpenedWindowProjection, StoredValueProjection } from "./protocol.ts";

export type SpreadsheetFormat = "csv" | "xlsx";
export type ImportFieldType = "text" | "number" | "boolean" | "date";
/** `header_rows` (1-based header row per sheet; missing or null = detect) and `keep_summary_rows` are XLSX only; CSV refuses them. */
export type ImportOptions = { delimiter: string; header: boolean; header_rows?: (number | null)[]; keep_summary_rows?: boolean };
/** Source grid layout. Hidden rows and columns use zero-based positions in the retained data. */
export type SourceLayout = { hidden_rows?: number[]; hidden_columns?: number[]; rows_above_header?: number; summary_row?: { row: number; cells: Array<{ column: number; aggregate: "total" | "average" | "count"; formula: string }> } };
export type FidelityFinding = {
  category: "native_equivalent" | "preserved_readable" | "converted" | "unsupported_safe_disabled" | "lossy_on_export";
  code: string; location: string; message: string; blocking: boolean;
};
export type SourceValue = {kind: "empty"} | {kind: "text" | "date"; value: string} | {kind: "number"; value: number} | {kind: "boolean"; value: boolean};
export type SourceStyle = { number_format: string | null; bold: boolean; italic?: boolean; fill: string | null; wrap: boolean; border: boolean; border_sides?: Array<"top" | "right" | "bottom" | "left">; alignment: string | null };
export type SourceCell = { value: SourceValue; formula: string | null; style: SourceStyle };
export type SourceWorkbook = { sheets: Array<{name: string; has_header: boolean; columns: Array<{name: string; width: number | null}>; rows: SourceCell[][]; layout?: SourceLayout}>; ledger: FidelityFinding[] };
/** For an untouched XLSX Text suggestion, `auto` asks Work to preserve source types when safe. */
export type ImportSelection = {
  column_types: (ImportFieldType | "auto")[][];
  extra_columns: Array<Array<{name: string; field_type: ImportFieldType}>>;
  /** CSV only. Takes precedence over the filename stem. */
  worksheet_name?: string;
  /** CSV only. Used to derive the worksheet name when no name is supplied. */
  source_filename?: string;
};
export type InteropMetadata =
  | { version: 1; sheets: Array<{schema_id: string; name: string; has_header: boolean; columns: Array<{field_id: string; name: string; width: number | null}>; rows: Array<{entity_id: string; styles: SourceStyle[]}>}> }
  | { version: 2; sheets: Array<{schema_id: string; name: string; has_header: boolean; columns: Array<{field_id: string; name: string}>}> };
/** Private outbound-only binding for the stock 128-row Driver Tracker. */
export type NativeTrackerExportPresentation = { version: number; rows: Array<{entity_id: string; styles: SourceStyle[]}> };
/** Private outbound-only binding for the native Budget collections and views. */
export type NativeBudgetExportPresentation = {
  version: number;
  active_view: string;
  views: Array<{id: string; name: string; collection_id: string}>;
  collections: Array<{collection_id: string; rows: Array<{entity_id: string; styles: SourceStyle[]}>}>;
};
export type ImportedProjection = { opened: OpenedProjection; metadata: InteropMetadata; ledger: FidelityFinding[] };
/** A working-size import reply: the first bounded window instead of the whole table. */
export type ImportedWindowProjection = { opened: OpenedWindowProjection; metadata: InteropMetadata; ledger: FidelityFinding[] };
export type SpreadsheetExport = { revision: string; bytes: ArrayBuffer; ledger: FidelityFinding[] };
export type SpreadsheetOperation =
  | {type: "inspect"; format: SpreadsheetFormat; csv_options: ImportOptions; profile?: "working_size"}
  | {type: "import"; format: SpreadsheetFormat; csv_options: ImportOptions; selection: Omit<ImportSelection, "worksheet_name" | "source_filename">; worksheet_name?: string | undefined; source_filename?: string | undefined; occurrence_id: string; install: boolean; profile?: "working_size"}
  | {type: "inspect_project"; metadata: InteropMetadata; profile?: "working_size"}
  | {type: "open_project"; occurrence_id: string; metadata: InteropMetadata; profile?: "working_size"}
  | {type: "reopen_imported_xlsx_working_size"; expected: OccurrenceProjection; occurrence_id: string}
  | {type: "export"; expected_revision: string; metadata: InteropMetadata; format: SpreadsheetFormat; collection: string}
  | {type: "export_xlsx_overwrite"; expected: OccurrenceProjection}
  | {type: "export_native_tables"; expected_revision: string; collection: string; format: SpreadsheetFormat}
  | {type: "export_native_tracker"; expected_revision: string; presentation: NativeTrackerExportPresentation; format: SpreadsheetFormat}
  | {type: "export_native_budget"; expected_revision: string; presentation: NativeBudgetExportPresentation; format: SpreadsheetFormat};
export type ScalarInput = {kind: "number"; input: string} | {kind: "text" | "date"; value: string} | {kind: "boolean"; value: boolean};
export type CleanupOperation =
  | {kind: "trim"; fields: FieldTarget[]}
  | {kind: "replace"; fields: FieldTarget[]; find: string; replacement: string}
  | {kind: "split"; source: FieldTarget; destinations: FieldTarget[]; separator: string}
  | {kind: "convert"; source: FieldTarget; destination: FieldTarget}
  | {kind: "fill"; fields: FieldTarget[]; input: ScalarInput}
  | {kind: "deduplicate"; entities: string[]; key_fields: string[]};
export type CleanupPreview = {preview_id: string; revision: string; changes: Array<{target: FieldTarget; before: FieldProjection | null; after: StoredValueProjection | null}>; removed_entities: string[]};
