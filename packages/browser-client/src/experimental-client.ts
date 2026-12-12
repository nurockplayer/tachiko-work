import type { A1Translation, RenderA1FormulaInput, TranslateA1FormulaInput } from "./runtime/protocol.ts";
import {
  projectTransferFromEntries,
  projectTransferFromFiles,
  type CanonicalProjectTransferEntry,
} from "./host/project-transfer.ts";
import type { ImportOptions, ImportSelection, ImportedWindowProjection, InteropMetadata, SpreadsheetExport, SpreadsheetFormat } from "./runtime/interop-protocol.ts";
import { DesignerRuntimeError, type DesignerClient } from "./runtime/client.ts";
import { WorkerDesignerClient } from "./runtime/worker-client.ts";
import { isCapacityFailure, isFormulaFailure } from "./runtime/protocol.ts";
import type {
  CanonicalProjectFile,
  CanonicalTreeExport,
  OccurrenceProjection,
  OpenedProjection,
  OpenedWindowProjection,
  NewTableColumnInput,
  ProjectExport,
  FieldConstraintInput,
  NumberFormat,
  DateFormat,
  CellStyleChange,
  FieldTarget,
  PublicationProjection,
  SelectionStatisticsRange,
  DuplicateCollectionProjection,
  PasteCellInput,
  PositionalCellMove,
  PositionalFormulaCopy,
  AutoSumProjection,
  AutoSumSelection,
  CapacityProjection,
  ProjectInspectionProjection,
} from "./runtime/protocol.ts";

export const EXPERIMENTAL_CLIENT_KIT_ID = "tachiko-designer-client-kit/v0-experimental";

const MAX_CANONICAL_PROJECT_FILE_COUNT = 20;
const MAX_PROJECT_TRANSFER_BYTES = 64 * 1024 * 1024;

/**
 * Public client surface exposed by the experimental kit.
 *
 * The application client keeps these storage and occurrence operations
 * optional so lightweight in-app implementations can provide only the
 * capabilities they need. The actual Worker client supplies all of them,
 * and the vendored kit makes that stronger contract explicit for consumers.
 */
export interface ExperimentalDesignerClient extends DesignerClient {
  inspectCurrentProject(): Promise<ProjectInspectionProjection>;
  translateA1Formula(input: TranslateA1FormulaInput): Promise<A1Translation>;
  renderA1Formula(input: RenderA1FormulaInput): Promise<A1Translation>;
  pasteCellsAt(expectedRevision: string, collection: string, row: number, column: number, rows: PasteCellInput[][]): Promise<PublicationProjection>;
  moveCellsAt(expectedRevision: string, collection: string, moves: PositionalCellMove[]): Promise<PublicationProjection>;
  copyFormulaAt(expectedRevision: string, request: PositionalFormulaCopy): Promise<PublicationProjection>;
  /** Write live totals just below the selection in one undoable revision. */
  autoSum(expectedRevision: string, selection: AutoSumSelection): Promise<AutoSumProjection>;
  rangeToTable(expectedRevision: string, range: SelectionStatisticsRange, name: string, hasHeader: boolean): Promise<DuplicateCollectionProjection>;
  queryCapacity(expectedRevision?: string): Promise<CapacityProjection>;
  /** Classify raw input in one Auto scalar cell. */
  editAuto(expectedRevision: string, target: FieldTarget, input: string, dateOrder?: "month_first" | "day_first"): Promise<PublicationProjection>;
  /** Explicit absence for one optional native scalar slot. */
  clearField(expectedRevision: string, target: FieldTarget): Promise<PublicationProjection>;
  /** Convert every value of one scalar column to another scalar type as one undoable edit. */
  changeColumnType(expectedRevision: string, collection: string, field: string, fieldType: string): Promise<PublicationProjection>;
  /** Strengthening refuses while any entity lacks a value; never fills or coerces. */
  setColumnRequiredness(expectedRevision: string, collection: string, field: string, required: boolean): Promise<PublicationProjection>;
  /** Replace one durable Text/Number constraint; `none` clears it. */
  setColumnConstraint(expectedRevision: string, collection: string, field: string, constraint: FieldConstraintInput): Promise<PublicationProjection>;
  /** Replace or clear one Number column's durable display format. */
  setColumnNumberFormat(expectedRevision: string, collection: string, field: string, numberFormat: NumberFormat | null): Promise<PublicationProjection>;
  /** Replace or clear one Date column's durable display format. */
  setColumnDateFormat(expectedRevision: string, collection: string, field: string, dateFormat: DateFormat | null): Promise<PublicationProjection>;
  setColumnAlignment(expectedRevision: string, collection: string, field: string, alignment: "left" | "center" | "right" | null): Promise<PublicationProjection>;
  setColumnWrap(expectedRevision: string, collection: string, field: string, wrap: boolean | null): Promise<PublicationProjection>;
  setCellStyle(expectedRevision: string, collection: string, entities: string[], fields: string[], changes: CellStyleChange[]): Promise<PublicationProjection>;
  setCellStyleRange(expectedRevision: string, collection: string, row: number, rowCount: number, fields: string[], changes: CellStyleChange[]): Promise<PublicationProjection>;
  setTableVisibility(expectedRevision: string, collection: string, entities: string[], fields: string[], hidden: boolean): Promise<PublicationProjection>;
  setColumnWidth(expectedRevision: string, collection: string, field: string, width: number | null): Promise<PublicationProjection>;
  /** Move one column to a zero-based index; the order is durable document state. */
  moveColumn(expected: string, collection: string, field: string, toIndex: number): Promise<PublicationProjection>;
  /** Move a worksheet to a zero-based index in the workbook. */
  moveCollection(expectedRevision: string, collection: string, toIndex: number): Promise<PublicationProjection>;
  exportNativeTablesSpreadsheet(expectedRevision: string, collection: string, format: SpreadsheetFormat): Promise<SpreadsheetExport>;
  exportProjectV3(expectedRevision: string, metadata?: InteropMetadata): Promise<ProjectExport>;
  /** Create a table whose session profile is the working-size one. */
  newTableWorkingSize(name: string, columns: NewTableColumnInput[]): Promise<OpenedWindowProjection>;
  newTrackerWorkingSize(): Promise<OpenedWindowProjection>;
  newBudgetWorkingSize(): Promise<OpenedWindowProjection>;
  importSpreadsheetWorkingSize(bytes: ArrayBuffer, format: SpreadsheetFormat, csvOptions: ImportOptions, selection: ImportSelection, validate?: (candidate: ImportedWindowProjection) => void): Promise<ImportedWindowProjection>;
  inspectImportedProjectWorkingSize(bytes: ArrayBuffer, metadata: InteropMetadata): Promise<OpenedWindowProjection>;
  openImportedProjectWorkingSize(bytes: ArrayBuffer, metadata: InteropMetadata): Promise<OpenedWindowProjection>;
  reopenImportedXlsxWorkingSize(expected: OccurrenceProjection): Promise<OpenedWindowProjection>;
  inspectProjectWorkingSize(bytes: ArrayBuffer): Promise<OpenedWindowProjection>;
  openProjectWorkingSize(bytes: ArrayBuffer): Promise<OpenedWindowProjection>;
  openCanonicalTree(files: readonly CanonicalProjectFile[]): Promise<OpenedProjection>;
  openCanonicalTreeWorkingSize(files: readonly CanonicalProjectFile[]): Promise<OpenedWindowProjection>;
  openLocalDocumentWorkingSize(bytes: ArrayBuffer): Promise<OpenedWindowProjection>;
  exportCanonicalTree(expectedRevision: string): Promise<CanonicalTreeExport>;
  exportPortableRo(expectedRevision: string, metadata?: InteropMetadata): Promise<ProjectExport>;
  verifyPortableRo(bytes: ArrayBuffer): Promise<void>;
  openPortableRo(bytes: ArrayBuffer): Promise<OpenedProjection>;
  openPortableRoWorkingSize(bytes: ArrayBuffer): Promise<OpenedWindowProjection>;
  observeOccurrence(): Promise<OccurrenceProjection>;
}

/**
 * Check the public canonical-tree shape before any bytes are dispatched to a
 * Worker. This is transport admission only; Rust remains the `.roproj`
 * parser and source of meaning.
 */
export function preflightCanonicalProjectEntries(
  entries: readonly CanonicalProjectTransferEntry[],
): void {
  if (entries.length > MAX_CANONICAL_PROJECT_FILE_COUNT) {
    throw new Error("A canonical .roproj directory cannot contain more than 20 files.");
  }
  const paths = new Set<string>();
  let total = 8 + 4;
  for (const entry of entries) {
    if (!isSafeRelativePath(entry.path) || paths.has(entry.path)) {
      throw new Error("The canonical project entries do not form one safe project directory.");
    }
    paths.add(entry.path);
    const pathBytes = new TextEncoder().encode(entry.path);
    if (pathBytes.byteLength > 65_535) {
      throw new Error("A selected project path exceeds the private host transfer profile.");
    }
    const bytes = new Uint8Array(entry.bytes);
    total += 2 + 4 + pathBytes.byteLength + bytes.byteLength;
    if (total > MAX_PROJECT_TRANSFER_BYTES) {
      throw new Error("The selected project exceeds the 64 MiB host transfer boundary.");
    }
  }
}

function isSafeRelativePath(path: string): boolean {
  return path.length > 0 && !path.startsWith("/") && !path.includes("\\") &&
    path.split("/").every((component) => component.length > 0 && component !== "." && component !== "..");
}

/**
 * Preflight and open a canonical tree through the public `openProject`
 * capability. Invalid entries fail before the capability is invoked.
 */
export async function openCanonicalTreeFromEntries(
  client: Pick<ExperimentalDesignerClient, "openProject">,
  entries: readonly CanonicalProjectTransferEntry[],
): Promise<OpenedProjection> {
  preflightCanonicalProjectEntries(entries);
  return client.openProject(projectTransferFromEntries(entries));
}

class PublicExperimentalDesignerClient extends WorkerDesignerClient {
  override async openCanonicalTree(
    files: readonly CanonicalProjectFile[],
  ): Promise<OpenedProjection> {
    return openCanonicalTreeFromEntries(this, files);
  }

  override async openCanonicalTreeWorkingSize(
    files: readonly CanonicalProjectFile[],
  ): Promise<OpenedWindowProjection> {
    preflightCanonicalProjectEntries(files);
    return this.openProjectWorkingSize(projectTransferFromEntries(files));
  }
}

export function createExperimentalDesignerClient(): ExperimentalDesignerClient {
  return new PublicExperimentalDesignerClient(
    () =>
      new Worker(new URL("./experimental-client.worker.js", import.meta.url), {
        type: "module",
        name: "tachiko-experimental-designer-runtime",
      }),
  );
}

export {
  DesignerRuntimeError,
  isCapacityFailure,
  isFormulaFailure,
  projectTransferFromEntries,
  projectTransferFromFiles,
};
export type { CellStyleChange, DesignerClient };
export type { CanonicalProjectTransferEntry } from "./host/project-transfer.ts";
export type { ImportedWindowProjection } from "./runtime/interop-protocol.ts";
export type {
  BootstrapProjection,
  ProjectInspectionProjection,
  CapacityFailureProjection,
  CapacityLimitName,
  CapacityLimits,
  CapacityProjection,
  CapacityUsage,
  CanonicalProjectFile,
  CanonicalTreeExport,
  CalculationProjection,
  CollectionSummary,
  ColumnProjection,
  CellAlignment,
  CellStylingCapability,
  ConstraintFailureProjection,
  ConstraintFailureReason,
  DiagnosticProjection,
  FailureCode,
  FailureProjection,
  FieldConstraint,
  FieldConstraintInput,
  NumberFormat,
  DateFormat,
  FieldBatchProjection,
  FormulaFailureCode,
  FormulaFailureProjection,
  FieldDependencyProjection,
  FieldExplanationProjection,
  FieldProjection,
  FieldTarget,
  NewTableColumnInput,
  SelectionStatisticsRange,
  DuplicateCollectionProjection,
  PasteCellInput,
  PositionalCellMove,
  PositionalFormulaCopy,
  AutoSumProjection,
  AutoSumRefusalCode,
  AutoSumSelection,
  AutoDateOrder,
  ScalarEditInput,
  TrackerCommand,
  OpenedProjection,
  OpenedWindowProjection,
  OccurrenceProjection,
  ProjectExport,
  PublicationProjection,
  StoredValueProjection,
  TableProjection,
} from "./runtime/protocol.ts";

export type { A1Geometry, A1SheetGeometry, A1Translation, AuthoredFormulaInput, A1TranslationNote, A1RefusalCode, RenderA1FormulaInput, TranslateA1FormulaInput } from "./runtime/protocol.ts";
