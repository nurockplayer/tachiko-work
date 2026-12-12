import type { A1Geometry, A1Translation, AuthoredFormulaInput, RenderA1FormulaInput, TranslateA1FormulaInput } from "./protocol.ts";
import type { CleanupOperation, CleanupPreview, ImportedProjection, ImportedWindowProjection, ImportOptions, ImportSelection, InteropMetadata, NativeBudgetExportPresentation, NativeTrackerExportPresentation, SourceWorkbook, SpreadsheetExport, SpreadsheetFormat, SpreadsheetOperation } from "./interop-protocol.ts";
import { projectTransferFromEntries } from "../host/project-transfer.ts";
import { isCapacityFailure } from "./protocol.ts";
import {
  DesignerRuntimeError,
  type DesignerClient,
} from "./client.ts";
import type {
  FormulaCopy,
  PositionalFormulaCopy,
  TrackerCommand,
  ScalarEditInput,
  PasteCellInput,
  PositionalCellMove,
  AutoSumProjection,
  AutoSumSelection,
  BootstrapProjection,
  ProjectInspectionProjection,
  CapacityProjection,
  CanonicalTreeExport,
  CanonicalProjectFile,
  ColumnProjection,
  DesignerRequest,
  DesignerResponse,
  FieldBatchProjection,
  FieldExplanationProjection,
  FieldConstraintInput,
  NumberFormat,
  DateFormat,
  CellStyleChange,
  FieldTarget,
  FieldProjection,
  OpenedProjection,
  OpenedWindowProjection,
  OccurrenceProjection,
  PublicationProjection,
  DuplicateCollectionProjection,
  KeyedGroupedSumDefinitionInput,
  KeyedGroupedSumProjection,
  KeyedGroupedSumPublishedProjection,
  NewTableColumnInput,
  ProjectExport,
  TableProjection,
  TableRowProjection,
  TableView,
  TableWindowProjection,
  LocatedInViewProjection,
  DistinctValuesProjection,
  FindDirection,
  FindInViewProjection,
  FindPosition,
  ColumnTotalsProjection,
  SelectionStatisticsProjection,
  SelectionStatisticsRange,
  GroupDimension,
  GroupKey,
  GroupScope,
  GroupTotalsProjection,
  WorkerReply,
  WorkerRequest,
} from "./protocol.ts";

function a1WireGeometry(geometry: A1Geometry) {
  return {
    header_row: geometry.headerRow,
    rows: geometry.rows,
    columns: geometry.columns,
    ...(geometry.sheets === undefined ? {} : {
      sheets: Object.fromEntries(Object.entries(geometry.sheets).map(([name, sheet]) => [
        name,
        {collection_id: sheet.collectionId, header_row: sheet.headerRow, rows: sheet.rows, columns: sheet.columns},
      ])),
    }),
  };
}

type PendingRequest = {
  resolve(response: Exclude<WorkerReply, { status: "error" }>): void;
  reject(error: Error): void;
};

export type DesignerWorkerFactory = () => Worker;

export class WorkerDesignerClient implements DesignerClient {
  readonly #worker: Worker;
  readonly #pending = new Map<number, PendingRequest>();
  #nextId = 1;

  constructor(createWorker: DesignerWorkerFactory) {
    this.#worker = createWorker();
    this.#worker.addEventListener("message", (event: MessageEvent<WorkerReply>) => {
      const pending = this.#pending.get(event.data.id);
      if (pending === undefined) return;
      this.#pending.delete(event.data.id);
      if (event.data.status === "error") {
        if (event.data.error.code === "capacity_exceeded" && !isCapacityFailure(event.data.error)) {
          pending.reject(new Error("Invalid Worker capacity failure."));
          return;
        }
        pending.reject(new DesignerRuntimeError(event.data.error));
      } else {
        pending.resolve(event.data);
      }
    });
    this.#worker.addEventListener("error", (event) => {
      const error = new Error(event.message || "The Designer Worker stopped unexpectedly.");
      for (const pending of this.#pending.values()) pending.reject(error);
      this.#pending.clear();
    });
  }

  async newTracker(): Promise<OpenedProjection> {
    return expectResponse("opened", await this.#command({type: "new_tracker", occurrence_id: freshOccurrenceId()}));
  }

  /** Create a Tracker whose session profile is the working-size one. */
  async newTrackerWorkingSize(): Promise<OpenedWindowProjection> {
    return expectResponse("opened_window", await this.#command({type: "new_tracker", occurrence_id: freshOccurrenceId(), profile: "working_size"}));
  }

  async #spreadsheet(operation: SpreadsheetOperation, bytes = new ArrayBuffer(0)): Promise<Exclude<WorkerReply, {status: "error"}>> {
    const copy = bytes.slice(0);
    return this.#send({id: this.#claimId(), kind: "spreadsheet", operation, bytes: copy}, [copy]);
  }

  async inspectSpreadsheet(bytes: ArrayBuffer, format: SpreadsheetFormat, csvOptions: ImportOptions, profile?: "working_size"): Promise<SourceWorkbook> {
    const reply = await this.#spreadsheet({type: "inspect", format, csv_options: csvOptions, ...(profile === undefined ? {} : {profile})}, bytes);
    if (reply.status !== "ok") throw new Error("Expected spreadsheet inspection.");
    return expectResponse("import_preview", reply.response);
  }

  async importSpreadsheet(bytes: ArrayBuffer, format: SpreadsheetFormat, csvOptions: ImportOptions, selection: ImportSelection, validate?: (candidate: ImportedProjection) => void): Promise<ImportedProjection> {
    const occurrence_id = freshOccurrenceId();
    // Read the selection at each phase: validate may change it before install.
    const operation = (install: boolean) => {
      const {worksheet_name, source_filename, ...columns} = selection;
      return {type: "import" as const, format, csv_options: csvOptions, selection: columns, worksheet_name, source_filename, occurrence_id, install};
    };
    const preview = await this.#spreadsheet(operation(false), bytes);
    if (preview.status !== "ok") throw new Error("Expected spreadsheet import preview.");
    const candidate = expectResponse("imported", preview.response);
    validate?.(candidate);
    const reply = await this.#spreadsheet(operation(true), bytes);
    if (reply.status !== "ok") throw new Error("Expected spreadsheet import.");
    return expectResponse("imported", reply.response);
  }

  async importSpreadsheetWorkingSize(bytes: ArrayBuffer, format: SpreadsheetFormat, csvOptions: ImportOptions, selection: ImportSelection, validate?: (candidate: ImportedWindowProjection) => void): Promise<ImportedWindowProjection> {
    const occurrence_id = freshOccurrenceId();
    // Read the selection at each phase: validate may change it before install.
    const operation = (install: boolean) => {
      const {worksheet_name, source_filename, ...columns} = selection;
      return {type: "import" as const, format, csv_options: csvOptions, selection: columns, worksheet_name, source_filename, occurrence_id, install, profile: "working_size" as const};
    };
    const preview = await this.#spreadsheet(operation(false), bytes);
    if (preview.status !== "ok") throw new Error("Expected spreadsheet import preview.");
    const candidate = expectResponse("imported_window", preview.response);
    validate?.(candidate);
    const reply = await this.#spreadsheet(operation(true), bytes);
    if (reply.status !== "ok") throw new Error("Expected spreadsheet import.");
    return expectResponse("imported_window", reply.response);
  }

  async inspectImportedProject(bytes: ArrayBuffer, metadata: InteropMetadata): Promise<OpenedProjection> {
    const reply = await this.#spreadsheet({type: "inspect_project", metadata}, bytes);
    if (reply.status !== "ok") throw new Error("Expected imported project inspection.");
    return expectResponse("opened", reply.response);
  }

  async openImportedProject(bytes: ArrayBuffer, metadata: InteropMetadata): Promise<OpenedProjection> {
    const reply = await this.#spreadsheet(
      {type: "open_project", occurrence_id: freshOccurrenceId(), metadata},
      bytes,
    );
    if (reply.status !== "ok") throw new Error("Expected imported project open.");
    return expectResponse("opened", reply.response);
  }

  async inspectImportedProjectWorkingSize(bytes: ArrayBuffer, metadata: InteropMetadata): Promise<OpenedWindowProjection> {
    const reply = await this.#spreadsheet({type: "inspect_project", metadata, profile: "working_size"}, bytes);
    if (reply.status !== "ok") throw new Error("Expected imported project inspection.");
    return expectResponse("opened_window", reply.response);
  }

  async openImportedProjectWorkingSize(bytes: ArrayBuffer, metadata: InteropMetadata): Promise<OpenedWindowProjection> {
    const reply = await this.#spreadsheet(
      {type: "open_project", occurrence_id: freshOccurrenceId(), metadata, profile: "working_size"},
      bytes,
    );
    if (reply.status !== "ok") throw new Error("Expected imported project open.");
    return expectResponse("opened_window", reply.response);
  }

  async reopenImportedXlsxWorkingSize(expected: OccurrenceProjection): Promise<OpenedWindowProjection> {
    const reply = await this.#spreadsheet({
      type: "reopen_imported_xlsx_working_size", expected, occurrence_id: freshOccurrenceId(),
    });
    if (reply.status !== "ok") throw new Error("Expected working-size XLSX reopen.");
    return expectResponse("opened_window", reply.response);
  }

  async exportSpreadsheet(expectedRevision: string, metadata: InteropMetadata, format: SpreadsheetFormat, collection: string): Promise<SpreadsheetExport> {
    const reply = await this.#spreadsheet({type: "export", expected_revision: expectedRevision, metadata, format, collection});
    if (reply.status !== "spreadsheet_exported") throw new Error("Expected spreadsheet export.");
    return reply.export;
  }

  async exportSpreadsheetOverwrite(expected: OccurrenceProjection): Promise<SpreadsheetExport> {
    const reply = await this.#spreadsheet({type: "export_xlsx_overwrite", expected});
    if (reply.status !== "spreadsheet_exported") throw new Error("Expected XLSX overwrite export.");
    return reply.export;
  }

  async exportNativeTablesSpreadsheet(expectedRevision: string, collection: string, format: SpreadsheetFormat): Promise<SpreadsheetExport> {
    const reply = await this.#spreadsheet({type: "export_native_tables", expected_revision: expectedRevision, collection, format});
    if (reply.status !== "spreadsheet_exported") throw new Error("Expected native tables spreadsheet export.");
    return reply.export;
  }

  async exportNativeTrackerSpreadsheet(expectedRevision: string, presentation: NativeTrackerExportPresentation, format: SpreadsheetFormat): Promise<SpreadsheetExport> {
    const reply = await this.#spreadsheet({type: "export_native_tracker", expected_revision: expectedRevision, presentation, format});
    if (reply.status !== "spreadsheet_exported") throw new Error("Expected native Tracker spreadsheet export.");
    return reply.export;
  }

  async exportNativeBudgetSpreadsheet(expectedRevision: string, presentation: NativeBudgetExportPresentation, format: SpreadsheetFormat): Promise<SpreadsheetExport> {
    const reply = await this.#spreadsheet({type: "export_native_budget", expected_revision: expectedRevision, presentation, format});
    if (reply.status !== "spreadsheet_exported") throw new Error("Expected native Budget spreadsheet export.");
    return reply.export;
  }

  async translateA1Formula(input: TranslateA1FormulaInput): Promise<A1Translation> {
    return expectResponse("a1_translation", await this.#command({type: "translate_a1_formula",
      expected_revision: input.expectedRevision, collection_id: input.collectionId,
      row_entity_id: input.rowEntityId, target_field_id: input.targetFieldId,
      text: input.text, geometry: a1WireGeometry(input.geometry),
    }));
  }

  async renderA1Formula(input: RenderA1FormulaInput): Promise<A1Translation> {
    return expectResponse("a1_translation", await this.#command({type: "render_a1_formula",
      expected_revision: input.expectedRevision, collection_id: input.collectionId,
      row_entity_id: input.rowEntityId, target_field_id: input.targetFieldId,
      geometry: a1WireGeometry(input.geometry),
    }));
  }

  async previewCleanup(expectedRevision: string, operation: CleanupOperation): Promise<CleanupPreview> {
    return expectResponse("cleanup_preview", await this.#command({type: "preview_cleanup", expected_revision: expectedRevision, operation}));
  }

  async commitCleanup(expectedRevision: string, previewId: string): Promise<PublicationProjection> {
    return expectResponse("published", await this.#command({type: "commit_cleanup", expected_revision: expectedRevision, preview_id: previewId}));
  }

  async newBudget(): Promise<OpenedProjection> {
    return expectResponse("opened", await this.#command({type: "new_budget", occurrence_id: freshOccurrenceId()}));
  }

  /** Create a Budget whose session profile is the working-size one. */
  async newBudgetWorkingSize(): Promise<OpenedWindowProjection> {
    return expectResponse("opened_window", await this.#command({type: "new_budget", occurrence_id: freshOccurrenceId(), profile: "working_size"}));
  }

  async newBlankWorkbook(): Promise<OpenedWindowProjection> {
    return expectResponse("opened_window", await this.#command({type: "new_blank_workbook", occurrence_id: freshOccurrenceId(), profile: "working_size"}));
  }

  async promoteFirstRowToHeaders(expectedRevision: string, collection: string): Promise<PublicationProjection> {
    return this.trackerCommand({type: "promote_first_row_to_headers", expected_revision: expectedRevision, collection});
  }

  async writeCellAt(expectedRevision: string, collection: string, row: number, column: number, input: ScalarEditInput): Promise<PublicationProjection> {
    return this.trackerCommand({type: "write_cell_at", expected_revision: expectedRevision, collection, row, column, input});
  }

  async pasteCellsAt(expectedRevision: string, collection: string, row: number, column: number, rows: PasteCellInput[][]): Promise<PublicationProjection> {
    return this.trackerCommand({type: "paste_cells_at", expected_revision: expectedRevision, collection, row, column, rows});
  }

  async moveCellsAt(expectedRevision: string, collection: string, moves: PositionalCellMove[]): Promise<PublicationProjection> {
    return this.trackerCommand({type: "move_cells_at", expected_revision: expectedRevision, collection, moves});
  }

  async autoSum(expectedRevision: string, selection: AutoSumSelection): Promise<AutoSumProjection> {
    return expectResponse("auto_sum", await this.#command({...selection, type: "auto_sum", expected_revision: expectedRevision}));
  }

  async newTable(name: string, columns: NewTableColumnInput[]): Promise<OpenedProjection> {
    return expectResponse("opened", await this.#command({type: "new_table", occurrence_id: freshOccurrenceId(), name, columns}));
  }

  /** Create a table whose session profile is the working-size one. */
  async newTableWorkingSize(name: string, columns: NewTableColumnInput[]): Promise<OpenedWindowProjection> {
    return expectResponse("opened_window", await this.#command({type: "new_table", occurrence_id: freshOccurrenceId(), name, columns, profile: "working_size"}));
  }

  async rangeToTable(expectedRevision: string, range: SelectionStatisticsRange, name: string, hasHeader: boolean): Promise<DuplicateCollectionProjection> {
    return expectResponse("duplicated", await this.#command({type: "range_to_table", expected_revision: expectedRevision, range, name, has_header: hasHeader}));
  }

  async duplicateCollection(expectedRevision: string, collection: string, name: string, columnNames?: Record<string, string>, toIndex?: number): Promise<DuplicateCollectionProjection> {
    const columns = columnNames === undefined ? {} : {column_names: columnNames};
    const copy = {expected_revision: expectedRevision, collection, name, ...columns};
    return expectResponse("duplicated", await this.#command(toIndex === undefined
      ? {type: "duplicate_collection", ...copy}
      : {type: "duplicate_collection_at", ...copy, to_index: toIndex}));
  }

  async moveCollection(expectedRevision: string, collection: string, toIndex: number): Promise<PublicationProjection> {
    return this.trackerCommand({type: "move_collection", expected_revision: expectedRevision, collection, to_index: toIndex});
  }

  async deleteTable(expectedRevision: string, collection: string): Promise<PublicationProjection> {
    return expectResponse("published", await this.#command({type: "delete_table", expected_revision: expectedRevision, collection}));
  }

  async addTable(expectedRevision: string, name: string, columns: NewTableColumnInput[]): Promise<DuplicateCollectionProjection> {
    return expectResponse("duplicated", await this.#command({type: "add_table", expected_revision: expectedRevision, name, columns}));
  }

  async renameTable(expectedRevision: string, collection: string, name: string): Promise<PublicationProjection> {
    return this.trackerCommand({type: "rename_table", expected_revision: expectedRevision, collection, name});
  }

  /** Forward typed commands, including insert_row position, unchanged to Rust. */
  async trackerCommand(request: TrackerCommand): Promise<PublicationProjection> {
    return expectResponse("published", await this.#command(request));
  }

  async editAuto(expectedRevision: string, target: FieldTarget, input: string, dateOrder?: "month_first" | "day_first"): Promise<PublicationProjection> {
    return expectResponse("published", await this.#command({type: "edit_scalar", expected_revision: expectedRevision, target, input: {kind: "auto", input, ...(dateOrder === undefined ? {} : {date_order: dateOrder})}}));
  }

  async clearField(expectedRevision: string, target: FieldTarget): Promise<PublicationProjection> {
    return expectResponse("published", await this.#command({type: "edit_scalar", expected_revision: expectedRevision, target, input: {kind: "clear"}}));
  }

  async changeColumnType(expectedRevision: string, collection: string, field: string, fieldType: string): Promise<PublicationProjection> {
    return this.trackerCommand({type: "change_column_type", expected_revision: expectedRevision, collection, field, field_type: fieldType});
  }

  async setColumnRequiredness(expectedRevision: string, collection: string, field: string, required: boolean): Promise<PublicationProjection> {
    return this.trackerCommand({type: "set_column_requiredness", expected_revision: expectedRevision, collection, field, required});
  }

  async setColumnConstraint(expectedRevision: string, collection: string, field: string, constraint: FieldConstraintInput): Promise<PublicationProjection> {
    return this.trackerCommand({type: "set_column_constraint", expected_revision: expectedRevision, collection, field, constraint});
  }

  async setColumnNumberFormat(expectedRevision: string, collection: string, field: string, numberFormat: NumberFormat | null): Promise<PublicationProjection> {
    return this.trackerCommand({type: "set_column_number_format", expected_revision: expectedRevision, collection, field, number_format: numberFormat});
  }

  async setColumnDateFormat(expectedRevision: string, collection: string, field: string, dateFormat: DateFormat | null): Promise<PublicationProjection> {
    return this.trackerCommand({type: "set_column_date_format", expected_revision: expectedRevision, collection, field, date_format: dateFormat});
  }

  async setColumnAlignment(expectedRevision: string, collection: string, field: string, alignment: "left" | "center" | "right" | null): Promise<PublicationProjection> {
    return this.trackerCommand({type: "set_column_alignment", expected_revision: expectedRevision, collection, field, alignment});
  }

  async setColumnWrap(expectedRevision: string, collection: string, field: string, wrap: boolean | null): Promise<PublicationProjection> {
    return this.trackerCommand({type: "set_column_wrap", expected_revision: expectedRevision, collection, field, wrap});
  }

  async setCellStyle(expectedRevision: string, collection: string, entities: string[], fields: string[], changes: CellStyleChange[]): Promise<PublicationProjection> {
    return this.trackerCommand({type: "set_cell_style", expected_revision: expectedRevision, collection, entities, fields, changes});
  }

  async setCellStyleRange(expectedRevision: string, collection: string, row: number, rowCount: number, fields: string[], changes: CellStyleChange[]): Promise<PublicationProjection> {
    return this.trackerCommand({type: "set_cell_style_range", expected_revision: expectedRevision, collection, row, row_count: rowCount, fields, changes});
  }

  async setTableVisibility(expectedRevision: string, collection: string, entities: string[], fields: string[], hidden: boolean): Promise<PublicationProjection> {
    return this.trackerCommand({type: "set_table_visibility", expected_revision: expectedRevision, collection, entities, fields, hidden});
  }

  async setColumnWidth(expectedRevision: string, collection: string, field: string, width: number | null): Promise<PublicationProjection> {
    return this.trackerCommand({type: "set_column_width", expected_revision: expectedRevision, collection, field, width});
  }

  async moveColumn(expected: string, collection: string, field: string, toIndex: number): Promise<PublicationProjection> {
    return this.trackerCommand({type: "move_column", expected_revision: expected, collection, field, to_index: toIndex});
  }

  async bootstrap(): Promise<BootstrapProjection> {
    return expectResponse(
      "bootstrap",
      await this.#command({
        type: "bootstrap",
        occurrence_id: freshOccurrenceId(),
      }),
    );
  }

  /** Recover the current imported mapping without reopening saved bytes. */
  async inspectCurrentProject(): Promise<ProjectInspectionProjection> {
    return expectResponse("project_inspected", await this.#command({type: "inspect_project"}));
  }

  async queryCapacity(expectedRevision?: string): Promise<CapacityProjection> {
    return expectResponse(
      "capacity",
      await this.#command(expectedRevision === undefined
        ? {type: "query_capacity"}
        : {type: "query_capacity", expected_revision: expectedRevision}),
    );
  }

  async inspectProject(bytes: ArrayBuffer): Promise<OpenedProjection> {
    // Inspection preserves the caller's bytes for the subsequent accepted open.
    const candidateBytes = bytes.slice(0);
    const reply = await this.#send(
      { id: this.#claimId(), kind: "inspect_project", bytes: candidateBytes },
      [candidateBytes],
    );
    if (reply.status !== "ok") {
      throw new Error(`Expected project inspection response, received '${reply.status}'.`);
    }
    return expectResponse("opened", reply.response);
  }

  async inspectProjectWorkingSize(bytes: ArrayBuffer): Promise<OpenedWindowProjection> {
    // Inspection preserves the caller's bytes for the subsequent accepted open.
    const candidateBytes = bytes.slice(0);
    const reply = await this.#send(
      { id: this.#claimId(), kind: "inspect_project", profile: "working_size", bytes: candidateBytes },
      [candidateBytes],
    );
    if (reply.status !== "ok") {
      throw new Error(`Expected project inspection response, received '${reply.status}'.`);
    }
    return expectResponse("opened_window", reply.response);
  }

  async openProject(bytes: ArrayBuffer): Promise<OpenedProjection> {
    const reply = await this.#send(
      {
        id: this.#claimId(),
        kind: "open_project",
        occurrence_id: freshOccurrenceId(),
        bytes,
      },
      [bytes],
    );
    if (reply.status !== "ok") {
      throw new Error(`Expected project open response, received '${reply.status}'.`);
    }
    return expectResponse("opened", reply.response);
  }

  async openProjectWorkingSize(bytes: ArrayBuffer): Promise<OpenedWindowProjection> {
    const reply = await this.#send(
      {
        id: this.#claimId(),
        kind: "open_project",
        occurrence_id: freshOccurrenceId(),
        profile: "working_size",
        bytes,
      },
      [bytes],
    );
    if (reply.status !== "ok") {
      throw new Error(`Expected project open response, received '${reply.status}'.`);
    }
    return expectResponse("opened_window", reply.response);
  }

  async openCanonicalTree(files: readonly CanonicalProjectFile[]): Promise<OpenedProjection> {
    return this.openProject(projectTransferFromEntries(files));
  }

  async openCanonicalTreeWorkingSize(files: readonly CanonicalProjectFile[]): Promise<OpenedWindowProjection> {
    return this.openProjectWorkingSize(projectTransferFromEntries(files));
  }

  async openLocalDocument(bytes: ArrayBuffer): Promise<OpenedProjection> {
    const reply = await this.#send(
      {
        id: this.#claimId(),
        kind: "open_local_document",
        occurrence_id: freshOccurrenceId(),
        bytes,
      },
      [bytes],
    );
    if (reply.status !== "ok") {
      throw new Error(`Expected local document open response, received '${reply.status}'.`);
    }
    return expectResponse("opened", reply.response);
  }

  async openLocalDocumentWorkingSize(bytes: ArrayBuffer): Promise<OpenedWindowProjection> {
    const reply = await this.#send(
      {
        id: this.#claimId(),
        kind: "open_local_document",
        occurrence_id: freshOccurrenceId(),
        profile: "working_size",
        bytes,
      },
      [bytes],
    );
    if (reply.status !== "ok") {
      throw new Error(`Expected local document open response, received '${reply.status}'.`);
    }
    return expectResponse("opened_window", reply.response);
  }

  async exportProject(expectedRevision: string, metadata?: InteropMetadata): Promise<ProjectExport> {
    const reply = await this.#send({
      id: this.#claimId(),
      kind: "export_project",
      expected_revision: expectedRevision,
      ...(metadata === undefined ? {} : { metadata }),
    });
    if (reply.status !== "project_exported") {
      throw new Error(`Expected project export, received '${reply.status}'.`);
    }
    return reply.export;
  }

  async exportProjectV3(expectedRevision: string, metadata?: InteropMetadata): Promise<ProjectExport> {
    const reply = await this.#send({
      id: this.#claimId(),
      kind: "export_project_v3",
      expected_revision: expectedRevision,
      ...(metadata === undefined ? {} : { metadata }),
    });
    if (reply.status !== "project_exported") {
      throw new Error(`Expected project export, received '${reply.status}'.`);
    }
    return reply.export;
  }

  async exportCanonicalTree(expectedRevision: string): Promise<CanonicalTreeExport> {
    const reply = await this.#send({
      id: this.#claimId(),
      kind: "export_canonical_tree",
      expected_revision: expectedRevision,
    });
    if (reply.status !== "canonical_tree_exported") {
      throw new Error(`Expected canonical tree export, received '${reply.status}'.`);
    }
    return reply.export;
  }

  async exportPortableRo(expectedRevision: string, metadata?: InteropMetadata): Promise<ProjectExport> {
    const reply = await this.#send({
      id: this.#claimId(),
      kind: "export_portable_ro",
      expected_revision: expectedRevision,
      ...(metadata === undefined ? {} : { metadata }),
    });
    if (reply.status !== "portable_ro_exported") {
      throw new Error(`Expected portable .ro export, received '${reply.status}'.`);
    }
    return reply.export;
  }

  async verifyPortableRo(bytes: ArrayBuffer): Promise<void> {
    const copy = bytes.slice(0);
    const reply = await this.#send(
      { id: this.#claimId(), kind: "verify_portable_ro", bytes: copy },
      [copy],
    );
    if (reply.status !== "ok" || reply.response.type !== "portable_ro_verified" || !reply.response.payload.accepted) {
      throw new Error(`Expected portable .ro verification, received '${reply.status}'.`);
    }
  }

  async openPortableRo(bytes: ArrayBuffer): Promise<OpenedProjection> {
    const reply = await this.#send(
      {
        id: this.#claimId(),
        kind: "open_portable_ro",
        occurrence_id: freshOccurrenceId(),
        bytes,
      },
      [bytes],
    );
    if (reply.status !== "ok") {
      throw new Error(`Expected portable .ro open response, received '${reply.status}'.`);
    }
    return expectResponse("opened", reply.response);
  }

  async openPortableRoWorkingSize(bytes: ArrayBuffer): Promise<OpenedWindowProjection> {
    const reply = await this.#send(
      {
        id: this.#claimId(),
        kind: "open_portable_ro",
        occurrence_id: freshOccurrenceId(),
        profile: "working_size",
        bytes,
      },
      [bytes],
    );
    if (reply.status !== "ok") {
      throw new Error(`Expected portable .ro open response, received '${reply.status}'.`);
    }
    return expectResponse("opened_window", reply.response);
  }

  async observeOccurrence(): Promise<OccurrenceProjection> {
    const reply = await this.#send({ id: this.#claimId(), kind: "observe_occurrence" });
    if (reply.status !== "ok") {
      throw new Error(`Expected occurrence observation, received '${reply.status}'.`);
    }
    return expectResponse("occurrence_observed", reply.response);
  }

  async closeProject(): Promise<void> {
    const reply = await this.#send({ id: this.#claimId(), kind: "close_project" });
    if (reply.status !== "closed") {
      throw new Error(`Expected project close, received '${reply.status}'.`);
    }
  }

  async queryTable(collection: string): Promise<TableProjection> {
    return expectResponse(
      "table",
      await this.#command({ type: "query_table", collection }),
    );
  }

  async queryTableWindow(
    expectedRevision: string,
    collection: string,
    view: TableView,
    start: number,
    count: number,
    options?: { display?: boolean },
  ): Promise<TableWindowProjection> {
    return expectResponse(
      "table_window",
      await this.#command({
        type: "query_table_window",
        expected_revision: expectedRevision,
        collection,
        view,
        start,
        count,
        ...(options?.display === undefined ? {} : { display: options.display }),
      }),
    );
  }

  async locateInView(
    expectedRevision: string,
    collection: string,
    view: TableView,
    entity: string,
  ): Promise<LocatedInViewProjection> {
    return expectResponse(
      "located_in_view",
      await this.#command({
        type: "locate_in_view",
        expected_revision: expectedRevision,
        collection,
        view,
        entity,
      }),
    );
  }

  async queryDistinctValues(
    expectedRevision: string,
    collection: string,
    view: TableView,
    field: string,
    limit: number,
  ): Promise<DistinctValuesProjection> {
    return expectResponse(
      "distinct_values",
      await this.#command({
        type: "query_distinct_values",
        expected_revision: expectedRevision,
        collection,
        view,
        field,
        limit,
      }),
    );
  }

  async findInView(
    expectedRevision: string,
    collection: string,
    view: TableView,
    query: string,
    fields: string[],
    from: FindPosition | undefined,
    direction: FindDirection,
  ): Promise<FindInViewProjection> {
    return expectResponse(
      "found_in_view",
      await this.#command({
        type: "find_in_view",
        expected_revision: expectedRevision,
        collection,
        view,
        query,
        fields,
        ...(from === undefined ? {} : { from }),
        direction,
      }),
    );
  }

  async querySelectionStatistics(
    expectedRevision: string,
    targets: FieldTarget[],
  ): Promise<SelectionStatisticsProjection> {
    return expectResponse(
      "selection_statistics",
      await this.#command({
        type: "query_selection_statistics",
        expected_revision: expectedRevision,
        targets,
      }),
    );
  }

  async querySelectionRangeStatistics(
    expectedRevision: string,
    range: SelectionStatisticsRange,
  ): Promise<SelectionStatisticsProjection> {
    return expectResponse(
      "selection_statistics",
      await this.#command({
        type: "query_selection_statistics",
        expected_revision: expectedRevision,
        range,
      }),
    );
  }

  async queryColumnTotals(
    expectedRevision: string,
    collection: string,
    entities: string[],
  ): Promise<ColumnTotalsProjection> {
    return expectResponse(
      "column_totals",
      await this.#command({
        type: "query_column_totals",
        expected_revision: expectedRevision,
        collection,
        entities,
      }),
    );
  }

  async queryViewTotals(
    expectedRevision: string,
    collection: string,
    view: TableView,
  ): Promise<ColumnTotalsProjection> {
    return expectResponse(
      "column_totals",
      await this.#command({
        type: "query_view_totals",
        expected_revision: expectedRevision,
        collection,
        view,
      }),
    );
  }

  async queryGroupTotals(
    expectedRevision: string,
    collection: string,
    dimensions: GroupDimension[],
    measures: string[],
    scope: GroupScope,
  ): Promise<GroupTotalsProjection> {
    return expectResponse(
      "group_totals",
      await this.#command({
        type: "query_group_totals",
        expected_revision: expectedRevision,
        collection,
        dimensions,
        measures,
        scope,
      }),
    );
  }

  async queryFields(
    expectedRevision: string,
    fields: FieldTarget[],
  ): Promise<FieldBatchProjection> {
    return expectResponse(
      "fields",
      await this.#command({
        type: "query_fields",
        expected_revision: expectedRevision,
        fields,
      }),
    );
  }

  async explainField(
    expectedRevision: string,
    target: FieldTarget,
  ): Promise<FieldExplanationProjection> {
    return expectResponse(
      "field_explanation",
      await this.#command({
        type: "explain_field",
        expected_revision: expectedRevision,
        target,
      }),
    );
  }

  async createKeyedGroupedSum(expectedRevision: string, definition: KeyedGroupedSumDefinitionInput): Promise<KeyedGroupedSumPublishedProjection> {
    return expectResponse("keyed_grouped_sum_published", await this.#command({type: "create_keyed_grouped_sum", expected_revision: expectedRevision, definition}));
  }

  async queryKeyedGroupedSum(definitionId: string): Promise<KeyedGroupedSumProjection> {
    return expectResponse("keyed_grouped_sum", await this.#command({type: "query_keyed_grouped_sum", definition_id: definitionId}));
  }

  async editNumber(
    expectedRevision: string,
    target: FieldTarget,
    input: string,
  ): Promise<PublicationProjection> {
    return expectResponse(
      "published",
      await this.#command({
        type: "edit_scalar",
        expected_revision: expectedRevision,
        target,
        input: { kind: "number", input },
      }),
    );
  }

  async editText(
    expectedRevision: string,
    target: FieldTarget,
    value: string,
  ): Promise<PublicationProjection> {
    return expectResponse(
      "published",
      await this.#command({
        type: "edit_scalar",
        expected_revision: expectedRevision,
        target,
        input: { kind: "text", value },
      }),
    );
  }

  async editBoolean(
    expectedRevision: string,
    target: FieldTarget,
    value: boolean,
  ): Promise<PublicationProjection> {
    return expectResponse(
      "published",
      await this.#command({
        type: "edit_scalar",
        expected_revision: expectedRevision,
        target,
        input: { kind: "boolean", value },
      }),
    );
  }

  async editDate(
    expectedRevision: string,
    target: FieldTarget,
    value: string,
  ): Promise<PublicationProjection> {
    return expectResponse(
      "published",
      await this.#command({
        type: "edit_scalar",
        expected_revision: expectedRevision,
        target,
        input: { kind: "date", value },
      }),
    );
  }

  async copyFormula(expectedRevision: string, request: FormulaCopy): Promise<PublicationProjection> {
    return expectResponse("published", await this.#command({ ...request, type: "copy_formula", expected_revision: expectedRevision }));
  }

  async copyFormulaAt(expectedRevision: string, request: PositionalFormulaCopy): Promise<PublicationProjection> {
    return expectResponse("published", await this.#command({ ...request, type: "copy_formula_at", expected_revision: expectedRevision }));
  }

  async updateFormula(
    expectedRevision: string,
    target: FieldTarget,
    source: string,
    authored?: AuthoredFormulaInput,
  ): Promise<PublicationProjection> {
    return expectResponse("published", await this.#command({
      type: "formula_update", expected_revision: expectedRevision, target, source,
      ...(authored === undefined ? {} : {authored: {text: authored.text, geometry: a1WireGeometry(authored.geometry)}}),
    }));
  }

  close(): void {
    this.#worker.terminate();
    const error = new Error("The Designer runtime was closed.");
    for (const pending of this.#pending.values()) pending.reject(error);
    this.#pending.clear();
  }

  async #command(request: DesignerRequest): Promise<DesignerResponse> {
    const reply = await this.#send({ id: this.#claimId(), kind: "command", request });
    if (reply.status !== "ok") {
      throw new Error(`Expected command response, received '${reply.status}'.`);
    }
    return reply.response;
  }

  #claimId(): number {
    const id = this.#nextId;
    this.#nextId += 1;
    return id;
  }

  #send(
    message: WorkerRequest,
    transfer: Transferable[] = [],
  ): Promise<Exclude<WorkerReply, { status: "error" }>> {
    return new Promise((resolve, reject) => {
      this.#pending.set(message.id, { resolve, reject });
      this.#worker.postMessage(message, transfer);
    });
  }
}

export function freshOccurrenceId(): string {
  if (typeof crypto.randomUUID === "function") return crypto.randomUUID();
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = ((bytes[6] ?? 0) & 0x0f) | 0x40;
  bytes[8] = ((bytes[8] ?? 0) & 0x3f) | 0x80;
  const hex = [...bytes].map((byte) => byte.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(
    16,
    20,
  )}-${hex.slice(20)}`;
}

function expectResponse(type: "a1_translation", response: DesignerResponse): A1Translation;
function expectResponse(type: "import_preview", response: DesignerResponse): SourceWorkbook;
function expectResponse(type: "imported", response: DesignerResponse): ImportedProjection;
function expectResponse(type: "imported_window", response: DesignerResponse): ImportedWindowProjection;
function expectResponse(type: "cleanup_preview", response: DesignerResponse): CleanupPreview;
function expectResponse(type: "capacity", response: DesignerResponse): CapacityProjection;
function expectResponse(type: "project_inspected", response: DesignerResponse): ProjectInspectionProjection;
function expectResponse(
  type: "bootstrap",
  response: DesignerResponse,
): BootstrapProjection;
function expectResponse(
  type: "opened",
  response: DesignerResponse,
): OpenedProjection;
function expectResponse(
  type: "opened_window",
  response: DesignerResponse,
): OpenedWindowProjection;
function expectResponse(
  type: "table",
  response: DesignerResponse,
): TableProjection;
function expectResponse(
  type: "table_window",
  response: DesignerResponse,
): TableWindowProjection;
function expectResponse(
  type: "located_in_view",
  response: DesignerResponse,
): LocatedInViewProjection;
function expectResponse(
  type: "distinct_values",
  response: DesignerResponse,
): DistinctValuesProjection;
function expectResponse(
  type: "found_in_view",
  response: DesignerResponse,
): FindInViewProjection;
function expectResponse(
  type: "selection_statistics",
  response: DesignerResponse,
): SelectionStatisticsProjection;
function expectResponse(
  type: "column_totals",
  response: DesignerResponse,
): ColumnTotalsProjection;
function expectResponse(
  type: "group_totals",
  response: DesignerResponse,
): GroupTotalsProjection;
function expectResponse(
  type: "fields",
  response: DesignerResponse,
): FieldBatchProjection;
function expectResponse(
  type: "field_explanation",
  response: DesignerResponse,
): FieldExplanationProjection;
function expectResponse(
  type: "published",
  response: DesignerResponse,
): PublicationProjection;
function expectResponse(type: "auto_sum", response: DesignerResponse): AutoSumProjection;
function expectResponse(
  type: "duplicated",
  response: DesignerResponse,
): DuplicateCollectionProjection;
function expectResponse(type: "keyed_grouped_sum", response: DesignerResponse): KeyedGroupedSumProjection;
function expectResponse(type: "keyed_grouped_sum_published", response: DesignerResponse): KeyedGroupedSumPublishedProjection;
function expectResponse(
  type: "occurrence_observed",
  response: DesignerResponse,
): OccurrenceProjection;
function expectResponse(
  type: DesignerResponse["type"],
  response: DesignerResponse,
): unknown {
  if (response.type !== type) {
    throw new Error(`Expected '${type}' response, received '${response.type}'.`);
  }
  // Validate the additive optional-field metadata without normalizing the
  // sparse Rust payload (or fabricating empty Text for absent slots).
  switch (response.type) {
    case "project_inspected":
      if (response.payload.import_metadata !== undefined) validateImportMetadata(response.payload.import_metadata);
      break;
    case "table": validateTablePresence(response.payload); break;
    case "table_window": validateTablePresence(response.payload); break;
    case "located_in_view": validateLocatedInView(response.payload); break;
    case "selection_statistics": validateSelectionStatistics(response.payload); break;
    case "column_totals": validateColumnTotals(response.payload); break;
    case "group_totals": validateGroupTotals(response.payload); break;
    case "opened": validateTablePresence(response.payload.table); break;
    case "opened_window": validateTablePresence(response.payload.window); break;
    case "imported": validateTablePresence(response.payload.opened.table); break;
    case "imported_window": validateTablePresence(response.payload.opened.window); break;
    case "fields": response.payload.fields.forEach(validateFieldPresence); break;
    case "published": validatePublication(response.payload); break;
    case "auto_sum":
    case "duplicated":
    case "keyed_grouped_sum_published": validatePublication(response.payload.publication); break;
    case "field_explanation":
      validateFieldPresence(response.payload.value);
      response.payload.direct_dependencies.forEach(dependency => validateFieldPresence(dependency.value));
      break;
    case "cleanup_preview":
      response.payload.changes.forEach(change => { if (change.before !== null) validateFieldPresence(change.before); });
      break;
    case "capacity": validateCapacity(response.payload); break;
  }
  return "payload" in response ? response.payload : undefined;
}

function validatePublication(publication: PublicationProjection): void {
  publication.changed?.forEach(validateFieldPresence);
  if (publication.import_metadata !== undefined) validateImportMetadata(publication.import_metadata);
}

function validateImportMetadata(metadata: unknown): void {
  const record = (value: unknown): value is Record<string, unknown> =>
    value !== null && typeof value === "object" && !Array.isArray(value);
  const nullableString = (value: unknown): boolean => value === null || typeof value === "string";
  const style = (value: unknown): boolean => record(value) &&
    nullableString(value.number_format) && nullableString(value.fill) && nullableString(value.alignment) &&
    typeof value.bold === "boolean" && typeof value.wrap === "boolean" && typeof value.border === "boolean";
  if (!record(metadata) || (metadata.version !== 1 && metadata.version !== 2) || !Array.isArray(metadata.sheets)) {
    throw new Error("Invalid Worker import metadata.");
  }
  const version = metadata.version;
  for (const sheet of metadata.sheets as unknown[]) {
    if (!record(sheet) || typeof sheet.schema_id !== "string" || typeof sheet.name !== "string" ||
        typeof sheet.has_header !== "boolean" || !Array.isArray(sheet.columns)) {
      throw new Error("Invalid Worker import metadata.");
    }
    const columns = sheet.columns as unknown[];
    if (!columns.every(column => record(column) &&
          typeof column.field_id === "string" && typeof column.name === "string" &&
          (version === 2 || column.width === null || (typeof column.width === "number" && Number.isFinite(column.width)))) ||
        (version === 1 && (!Array.isArray(sheet.rows) || !sheet.rows.every((row: unknown) =>
          record(row) && typeof row.entity_id === "string" && Array.isArray(row.styles) &&
          row.styles.length === columns.length && row.styles.every(style))))) {
      throw new Error("Invalid Worker import metadata.");
    }
  }
}

const CAPACITY_LIMITS = [
  "collections", "table_fields", "table_rows", "total_entities", "populated_cells",
  "formulas", "formula_ast_nodes", "dependency_edges",
] as const;

function validateCapacity(capacity: CapacityProjection): void {
  const nonnegativeInteger = (value: unknown): value is number => Number.isSafeInteger(value) && (value as number) >= 0;
  if (capacity === null || typeof capacity !== "object" ||
      typeof capacity.revision !== "string" ||
      capacity.usage === null || typeof capacity.usage !== "object" ||
      capacity.limits === null || typeof capacity.limits !== "object") {
    throw new Error("Invalid Worker capacity projection.");
  }
  const usage = capacity.usage;
  const limits = capacity.limits;
  const usageCounts = [usage.collections, usage.total_entities, usage.populated_cells, usage.formulas,
    usage.formula_ast_nodes, usage.dependency_edges];
  if (!usageCounts.every(nonnegativeInteger) || !CAPACITY_LIMITS.every(limit => nonnegativeInteger(limits[limit])) ||
      usage.tables === null || typeof usage.tables !== "object" || Array.isArray(usage.tables)) {
    throw new Error("Invalid Worker capacity projection.");
  }
  for (const table of Object.values(usage.tables)) {
    if (table === null || typeof table !== "object" ||
        !nonnegativeInteger(table.rows) || !nonnegativeInteger(table.fields)) {
      throw new Error("Invalid Worker capacity projection.");
    }
  }
}

function validateCalculatedResult(result: unknown): void {
  if (result !== null && typeof result === "object" && !Array.isArray(result)) {
    const tagged = result as Record<string, unknown>;
    switch (tagged.kind) {
      case "number": if (typeof tagged.value === "number" && Number.isFinite(tagged.value)) return; break;
      case "text": if (typeof tagged.value === "string") return; break;
      case "boolean": if (typeof tagged.value === "boolean") return; break;
      case "reference": if (typeof tagged.entity === "string") return; break;
      case "date": {
        if (typeof tagged.value !== "string" || !/^(?!0000)\d{4}-\d{2}-\d{2}$/.test(tagged.value)) break;
        const date = new Date(`${tagged.value}T00:00:00Z`);
        if (Number.isFinite(date.getTime()) && date.toISOString().slice(0, 10) === tagged.value) return;
        break;
      }
    }
  }
  throw new Error("Invalid Worker calculated result.");
}

function validateFieldPresence(field: FieldProjection): void {
  // An absent result means Number; preserve the compact numeric wire payload.
  if (field.calculated?.status === "value" && field.calculated.result !== undefined) {
    validateCalculatedResult(field.calculated.result);
  }
  if (field.blank !== undefined && typeof field.blank !== "boolean") {
    throw new Error("Invalid Worker field blank flag.");
  }
  if (field.blank === true && (field.stored !== null || field.formula !== null || field.calculated !== null)) {
    throw new Error("Invalid Worker blank field payload.");
  }
  // Presence is the stored literal/reference or formula definition, independent
  // of whether calculation succeeded. Absence must be explicit blank:true.
  if (field.blank !== true && field.stored == null && field.formula == null) {
    throw new Error("Invalid Worker non-blank field payload.");
  }
}

const byteOrder = new TextEncoder();

function compareBytes(left: Uint8Array, right: Uint8Array): number {
  const length = Math.min(left.length, right.length);
  for (let index = 0; index < length; index += 1) {
    if (left[index] !== right[index]) return left[index]! < right[index]! ? -1 : 1;
  }
  return Math.sign(left.length - right.length);
}

/** Mirrors the semantic declaration: unique literals in strict byte order. */
function strictlyByteOrdered(values: readonly string[]): boolean {
  let previous: Uint8Array | undefined;
  for (const value of values) {
    const bytes = byteOrder.encode(value);
    if (previous !== undefined && compareBytes(previous, bytes) >= 0) return false;
    previous = bytes;
  }
  return true;
}

function validateColumnConstraint(column: ColumnProjection): void {
  const constraint = column.constraint;
  if (constraint === undefined) return;
  if (constraint.kind === "text_literal_set") {
    if (column.field_type !== "text" ||
        !Array.isArray(constraint.values) || constraint.values.length === 0 ||
        !constraint.values.every(value => typeof value === "string") ||
        !strictlyByteOrdered(constraint.values) ||
        !Array.isArray(column.dropdown_options) ||
        column.dropdown_options.length !== constraint.values.length ||
        column.dropdown_options.some((value, index) => value !== constraint.values[index])) {
      throw new Error("Invalid Worker column constraint.");
    }
    return;
  }
  if (constraint.kind === "number_inclusive_range") {
    if (column.field_type !== "number" ||
        !Number.isFinite(constraint.min) || !Number.isFinite(constraint.max) ||
        constraint.min > constraint.max) {
      throw new Error("Invalid Worker column constraint.");
    }
    return;
  }
  throw new Error("Invalid Worker column constraint.");
}

function validateColumnNumberFormat(column: ColumnProjection): void {
  const format = column.number_format;
  if (format === undefined) return;
  if (format === null || typeof format !== "object") {
    throw new Error("Invalid Worker column number format.");
  }
  const kind = format.kind as { type?: unknown; code?: unknown; pattern?: unknown } | null;
  // Mirror Rust's closed wire: exact member sets on the format and each kind.
  const exactKeys = (value: object, keys: string[]) =>
    Object.keys(value).length === keys.length && keys.every((key) => Object.hasOwn(value, key));
  const validKind = kind !== null && typeof kind === "object" && (
    ((kind.type === "plain" || kind.type === "percent") && exactKeys(kind, ["type"])) ||
    (kind.type === "currency" && exactKeys(kind, ["type", "code"]) &&
      typeof kind.code === "string" && /^[A-Z]{3}$/.test(kind.code)) ||
    (kind.type === "time" && exactKeys(kind, ["type", "pattern"]) &&
      typeof kind.pattern === "string" && ["h:mm", "hh:mm", "hh:mm:ss", "[h]:mm", "[h]:mm:ss"].includes(kind.pattern) &&
      format.decimals === 0 && format.thousands_separator === false));
  if ((column.field_type !== "number" && column.field_type !== "auto") ||
      !exactKeys(format, ["decimals", "kind", "thousands_separator"]) ||
      !Number.isInteger(format.decimals) ||
      format.decimals < 0 || format.decimals > 10 || typeof format.thousands_separator !== "boolean" || !validKind) {
    throw new Error("Invalid Worker column number format.");
  }
}

function validateSelectionStatistics(stats: SelectionStatisticsProjection): void {
  for (const count of [stats.count, stats.numerical_count, stats.error_count]) {
    if (!Number.isInteger(count) || count < 0) {
      throw new Error("Invalid Worker selection statistics count.");
    }
  }
  for (const value of [stats.sum, stats.average, stats.min, stats.max]) {
    if (value !== null && !Number.isFinite(value)) {
      throw new Error("Invalid Worker selection statistic.");
    }
  }
}

function validateColumnTotals(totals: ColumnTotalsProjection): void {
  if (!Number.isInteger(totals.rows) || totals.rows < 0) {
    throw new Error("Invalid Worker column totals row count.");
  }
  for (const total of Object.values(totals.column_totals)) {
    if (total !== null && !Number.isFinite(total)) {
      throw new Error("Invalid Worker column total.");
    }
  }
}

function validateGroupTotals(totals: GroupTotalsProjection): void {
  if (!Number.isInteger(totals.rows) || totals.rows < 0) {
    throw new Error("Invalid Worker group totals row count.");
  }
  validateGroupTotalValues(totals.totals, totals.measures.length);
  for (const group of totals.groups) {
    if (!Number.isInteger(group.rows) || group.rows < 0) {
      throw new Error("Invalid Worker group row count.");
    }
    if (group.keys.length !== totals.dimensions.length) {
      throw new Error("Invalid Worker group key count.");
    }
    group.keys.forEach(validateGroupKey);
    validateGroupTotalValues(group.totals, totals.measures.length);
  }
}

function validateGroupTotalValues(values: (number | null)[], measures: number): void {
  if (values.length !== measures) {
    throw new Error("Invalid Worker group total count.");
  }
  for (const total of values) {
    if (total !== null && !Number.isFinite(total)) {
      throw new Error("Invalid Worker group total.");
    }
  }
}

function validateGroupKey(key: GroupKey): void {
  if (key === null || typeof key !== "object") {
    throw new Error("Invalid Worker group key.");
  }
  switch (key.kind) {
    case "boolean":
      if (typeof key.value !== "boolean") throw new Error("Invalid Worker group key value.");
      return;
    case "date":
    case "month":
    case "year":
    case "text":
      if (typeof key.value !== "string") throw new Error("Invalid Worker group key value.");
      return;
    case "blank":
      if (Object.hasOwn(key, "value")) throw new Error("Invalid Worker group key value.");
      return;
    default:
      throw new Error("Invalid Worker group key kind.");
  }
}

function validateLocatedInView(located: LocatedInViewProjection): void {
  if (located.result === "found") {
    if (!Number.isInteger(located.index) || located.index! < 0) {
      throw new Error("Invalid Worker located-in-view position.");
    }
    return;
  }
  if (located.result !== "filtered_out" || located.index !== undefined) {
    throw new Error("Invalid Worker located-in-view result.");
  }
}

function validateTablePresence(
  table: Pick<TableProjection, "columns"> & { rows: TableRowProjection[] },
): void {
  const columns = new Map(table.columns.map((column, index) => {
    if (typeof column.required !== "boolean") throw new Error("Invalid Worker column requiredness.");
    if (column.display_name_explicit !== undefined && column.display_name_explicit !== true) {
      throw new Error("Invalid Worker column display_name_explicit.");
    }
    validateColumnConstraint(column);
    validateColumnNumberFormat(column);
    if (column.date_format !== undefined && (column.field_type !== "date" || !["iso", "mdy", "dmy", "ymd_slash", "ymd_cjk", "month_day_year", "day_month_year"].includes(column.date_format))) {
      throw new Error("Invalid Worker column date format.");
    }
    return [column.id, {required: column.required, index}];
  }));
  if (columns.size !== table.columns.length) throw new Error("Invalid Worker duplicate column identity.");
  for (const row of table.rows) {
    if (row.blank_fields !== undefined && (!Array.isArray(row.blank_fields) ||
      !row.blank_fields.every(field => typeof field === "string"))) {
      throw new Error("Invalid Worker row blank_fields.");
    }
    // Every Rust table producer partitions all declared columns into present
    // fields and absent IDs, including capacity tables and opened/imported tables.
    const covered = new Set<string>();
    let lastBlankIndex = -1;
    for (const id of row.blank_fields ?? []) {
      const column = columns.get(id);
      if (column === undefined || column.required || column.index <= lastBlankIndex) {
        throw new Error("Invalid Worker sparse row presence.");
      }
      covered.add(id);
      lastBlankIndex = column.index;
    }
    for (const field of row.fields) {
      validateFieldPresence(field);
      const id = field.target.field;
      if (field.blank === true || field.target.entity !== row.id || !columns.has(id) || covered.has(id)) {
        throw new Error("Invalid Worker sparse row presence.");
      }
      covered.add(id);
    }
    if (covered.size !== columns.size) {
      throw new Error("Invalid Worker sparse row presence.");
    }
  }
}
