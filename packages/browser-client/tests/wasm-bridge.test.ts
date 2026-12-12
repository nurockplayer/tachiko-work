import { afterEach, describe, expect, it, vi } from "vitest";
import { createDesignerWasmBridge } from "../src/runtime/wasm-bridge.ts";
import type { SpreadsheetOperation } from "../src/runtime/interop-protocol.ts";

const operation: Extract<SpreadsheetOperation, { type: "export" }> = {
  type: "export", expected_revision: "resident/1", format: "xlsx", collection: "sheet",
  metadata: { version: 1, sheets: [] },
};

async function fixture(receiptLength: number, arenaLength: number, responseType = "spreadsheet_exported", payload?: unknown) {
  const memory = new WebAssembly.Memory({ initial: 66 });
  const responseOffset = 4 * 1024 * 1024 + 8192;
  const outputOffset = responseOffset + 8192;
  const response = new TextEncoder().encode(JSON.stringify({
    status: "ok", response: { type: responseType, payload: payload ?? {
      revision: "resident/1", byte_length: receiptLength, ledger: [],
    } },
  }));
  new Uint8Array(memory.buffer, responseOffset, response.length).set(response);
  new Uint8Array(memory.buffer, outputOffset, 4).set([1, 2, 3, 99]);
  const pointer = vi.fn(() => outputOffset);
  const release = vi.fn(() => { new Uint8Array(memory.buffer, outputOffset, 4).fill(0); });
  const selectedExport = vi.fn();
  const reserve = vi.fn((_length: number) => 0);
  const exports = {
    memory,
    tachiko_designer_request_reserve: reserve,
    tachiko_designer_request_run: () => undefined,
    tachiko_designer_request_limit: () => 65_536,
    tachiko_designer_project_reserve: () => 4096,
    tachiko_designer_spreadsheet_run: () => undefined,
    tachiko_designer_project_export_v3: selectedExport,
    tachiko_designer_project_export: selectedExport,
    tachiko_designer_portable_ro_export: selectedExport,
    tachiko_designer_response_ptr: () => responseOffset,
    tachiko_designer_response_len: () => response.length,
    tachiko_designer_project_ptr: pointer,
    tachiko_designer_project_len: () => arenaLength,
    tachiko_designer_project_release: release,
  };
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response()));
  vi.spyOn(WebAssembly, "instantiateStreaming").mockResolvedValue({
    instance: { exports }, module: {},
  });
  return { bridge: await createDesignerWasmBridge("/runtime.wasm"), memory, pointer, release, selectedExport, reserve };
}

afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });

describe("resident project inspection WASM transport", () => {
  it.each([false, true])("preserves optional import metadata (%s)", async present => {
    const payload = {revision: "resident/1", ...(present ? {import_metadata: {version: 2, sheets: []}} : {})};
    const {bridge} = await fixture(0, 0, "project_inspected", payload);
    expect(bridge.request({type: "inspect_project"})).toEqual({
      status: "ok", response: {type: "project_inspected", payload},
    });
  });
});

describe("table WASM projection transport", () => {
  it.each([false, true])("preserves explicit-name presence without inferring it from spelling (%s)", async explicit => {
    const column = {id: "field", key: "column_1", display_name: "column_1", field_type: "text", required: false,
      ...(explicit ? {display_name_explicit: true} : {})};
    const payload = {revision: "resident/0", collection: {id: "sheet", key: "sheet_1", display_name: "sheet_1", headerless: false, data_start_row: 2, entity_count: 0},
      columns: [column], rows: []};
    const {bridge} = await fixture(0, 0, "table", payload);
    expect(bridge.request({type: "query_table", collection: "sheet"})).toEqual({status: "ok", response: {type: "table", payload}});
  });
});

describe("selection statistics WASM transport", () => {
  it("sends a compact rectangle through the ordinary request arena and preserves statistics", async () => {
    const stats = {revision: "resident/0", count: 20_000, numerical_count: 20_000,
      sum: 60_000, average: 3, min: 2, max: 4, error_count: 0};
    const {bridge, memory, reserve} = await fixture(0, 0, "selection_statistics", stats);
    const request = {type: "query_selection_statistics" as const, expected_revision: "resident/0",
      range: {collection: "sheet_1", first: "row-00001", last: "row-10000", fields: ["left", "right"]}};
    const bytes = new TextEncoder().encode(JSON.stringify(request));
    expect(bytes.length).toBeLessThan(1_024);
    expect(bridge.request(request)).toEqual({status: "ok", response: {type: "selection_statistics", payload: stats}});
    expect(reserve).toHaveBeenCalledWith(bytes.length);
    expect(JSON.parse(new TextDecoder().decode(new Uint8Array(memory.buffer, 0, bytes.length)))).toEqual(request);
  });
});

describe("spreadsheet WASM export receipt", () => {
  it.each([[2, 3], [4, 3]])("rejects receipt %i for arena %i before reading bytes and releases it", async (receipt, arena) => {
    const { bridge, pointer, release } = await fixture(receipt, arena);
    expect(() => bridge.spreadsheet(operation, new Uint8Array())).toThrow("did not match its receipt");
    expect(pointer).not.toHaveBeenCalled();
    expect(release).toHaveBeenCalledOnce();
  });

  it("copies exactly the matching arena before releasing its storage", async () => {
    const { bridge, release } = await fixture(3, 3);
    const result = bridge.spreadsheet(operation, new Uint8Array());
    expect(result.status).toBe("spreadsheet_exported");
    if (result.status !== "spreadsheet_exported") throw new Error("Expected export");
    expect([...new Uint8Array(result.export.bytes)]).toEqual([1, 2, 3]);
    expect(release).toHaveBeenCalledOnce();
  });
});


describe("selected v3 WASM export ownership", () => {
  it("routes selected export and copies opaque bytes before arena release", async () => {
    const { bridge, release, selectedExport } = await fixture(3, 3, "project_exported");
    const result = bridge.exportProjectV3("resident/1");
    expect(selectedExport).toHaveBeenCalledOnce();
    expect(result.status).toBe("ok");
    if (result.status !== "ok") throw new Error("Expected selected export");
    expect(result.export.revision).toBe("resident/1");
    expect(result.export).not.toHaveProperty("import_metadata");
    expect([...new Uint8Array(result.export.bytes)]).toEqual([1, 2, 3]);
    expect(release).toHaveBeenCalledOnce();
  });

  it("rejects a mismatched receipt and releases the arena", async () => {
    const { bridge, release } = await fixture(4, 3, "project_exported");
    expect(() => bridge.exportProjectV3("resident/1")).toThrow("did not match its receipt");
    expect(release).toHaveBeenCalledOnce();
  });

  it("releases the arena when the response has the wrong operation type", async () => {
    const { bridge, release } = await fixture(3, 3);
    expect(() => bridge.exportProjectV3("resident/1")).toThrow("Expected 'project_exported'");
    expect(release).toHaveBeenCalledOnce();
  });
});

describe("import mapping export companion", () => {
  it.each(["exportProject", "exportProjectV3", "exportPortableRo"] as const)("%s retains the companion outside the bytes", async method => {
    const metadata = { version: 1, sheets: [{ schema_id: "sheet_1", name: "Renamed Input", has_header: true,
      columns: [], rows: [] }, { schema_id: "table_3", name: "A Added", has_header: true, columns: [], rows: [] }] };
    const response = method === "exportPortableRo" ? "portable_ro_exported" : "project_exported";
    const { bridge, release } = await fixture(3, 3, response, {
      revision: "resident/5", byte_length: 3, import_metadata: metadata,
    });
    const result = bridge[method]("resident/5");
    if (result.status !== "ok") throw new Error("Expected export");
    expect(result.export.import_metadata).toEqual(metadata);
    expect([...new Uint8Array(result.export.bytes)]).toEqual([1, 2, 3]);
    expect(release).toHaveBeenCalledOnce();
  });
});

describe("private metadata request transport", () => {
  function metadataOperation(type: "export" | "inspect_project", size: number): SpreadsheetOperation {
    const value: Extract<SpreadsheetOperation, { type: "export" | "inspect_project" }> = type === "export" ? structuredClone(operation)
      : { type, metadata: { version: 1, sheets: [] } };
    const sheet = { schema_id: "s", name: "", has_header: true, columns: [], rows: [] };
    value.metadata.sheets.push(sheet);
    sheet.name = "x".repeat(size - new TextEncoder().encode(JSON.stringify(value)).length);
    return value;
  }

  it.each(["export", "inspect_project"] as const)("allows only %s through the metadata arena", async type => {
    const { bridge, reserve } = await fixture(3, 3);
    bridge.spreadsheet(metadataOperation(type, 4 * 1024 * 1024), new Uint8Array());
    expect(reserve).toHaveBeenLastCalledWith(4 * 1024 * 1024);
    reserve.mockClear();
    const refusal = bridge.spreadsheet(metadataOperation(type, 4 * 1024 * 1024 + 1), new Uint8Array());
    expect(refusal.status).toBe("error");
    expect(reserve).not.toHaveBeenCalled();
  });

  it("keeps ordinary requests and non-metadata spreadsheet operations at 64 KiB", async () => {
    const { bridge, reserve } = await fixture(3, 3);
    expect(bridge.request({ type: "query_table", collection: "x".repeat(65_536) }).status).toBe("error");
    expect(bridge.spreadsheet({ type: "inspect", format: "csv", csv_options: {
      delimiter: "x".repeat(65_536), header: true,
    } }, new Uint8Array()).status).toBe("error");
    expect(reserve).not.toHaveBeenCalled();
  });
});

describe("A1 translation WASM wire transport", () => {
  it.each(["B3*C3", "SUM(B2:B3)"])("preserves the request and reply for %s", async text => {
    const memory = new WebAssembly.Memory({initial: 1});
    const request = {type: "translate_a1_formula" as const, expected_revision: "resident/0", collection_id: "Items",
      row_entity_id: "r2", target_field_id: "total", text,
      geometry: {header_row: 1, rows: ["r1", "r2", "r3"], columns: ["name", "qty", "price", "total"]}};
    const reply = text === "B3*C3"
      ? {status: "ok", response: {type: "a1_translation", payload: {revision: "resident/0", source: "[.qty]*[.price]", notes: [], origin: "generated"}}}
      : {status: "error", error: {code: "unsupported_range", message: "Unsupported range", current_revision: "resident/0", diagnostics: [], span: {start: 0, end: 10}}};
    const encoded = new TextEncoder().encode(JSON.stringify(reply));
    let length = 0;
    const run = vi.fn(() => {
      expect(JSON.parse(new TextDecoder().decode(new Uint8Array(memory.buffer, 0, length)))).toEqual(request);
      new Uint8Array(memory.buffer, 8192, encoded.length).set(encoded);
    });
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response()));
    vi.spyOn(WebAssembly, "instantiateStreaming").mockResolvedValue({instance: {exports: {
      memory, tachiko_designer_request_reserve: (size: number) => {length = size; return 0;},
      tachiko_designer_request_run: run, tachiko_designer_request_limit: () => 65_536,
      tachiko_designer_response_ptr: () => 8192,
      tachiko_designer_response_len: () => encoded.length,
    }}, module: {}});
    const bridge = await createDesignerWasmBridge("/runtime.wasm");
    expect(bridge.request(request)).toEqual(reply);
    expect(run).toHaveBeenCalledOnce();
  });
});

describe("working-size WASM project transport", () => {
  async function arenaFixture() {
    const memory = new WebAssembly.Memory({ initial: 66 });
    const responseOffset = 4 * 1024 * 1024 + 8192;
    const response = new TextEncoder().encode(JSON.stringify({
      status: "ok",
      response: { type: "opened_window", payload: { profile: "working_size", bootstrap: {}, window: {} } },
    }));
    new Uint8Array(memory.buffer, responseOffset, response.length).set(response);
    const projectReserve = vi.fn(() => 4096);
    const exports = {
      memory,
      tachiko_designer_request_reserve: vi.fn(() => 0),
      tachiko_designer_request_limit: () => 65_536,
      tachiko_designer_project_reserve: projectReserve,
      tachiko_designer_response_ptr: () => responseOffset,
      tachiko_designer_response_len: () => response.length,
      tachiko_designer_project_inspect: vi.fn(),
      tachiko_designer_project_inspect_working_size: vi.fn(),
      tachiko_designer_project_open: vi.fn(),
      tachiko_designer_project_open_working_size: vi.fn(),
      tachiko_designer_project_open_local_document: vi.fn(),
      tachiko_designer_project_open_local_document_working_size: vi.fn(),
      tachiko_designer_portable_ro_open: vi.fn(),
      tachiko_designer_portable_ro_open_working_size: vi.fn(),
    };
    vi.stubGlobal("fetch", vi.fn().mockResolvedValue(new Response()));
    vi.spyOn(WebAssembly, "instantiateStreaming").mockResolvedValue({ instance: { exports }, module: {} });
    return { bridge: await createDesignerWasmBridge("/runtime.wasm"), exports, projectReserve };
  }

  it.each([
    ["inspectProjectWorkingSize", "tachiko_designer_project_inspect_working_size", "tachiko_designer_project_inspect", false],
    ["openProjectWorkingSize", "tachiko_designer_project_open_working_size", "tachiko_designer_project_open", true],
    ["openLocalDocumentWorkingSize", "tachiko_designer_project_open_local_document_working_size", "tachiko_designer_project_open_local_document", true],
    ["openPortableRoWorkingSize", "tachiko_designer_portable_ro_open_working_size", "tachiko_designer_portable_ro_open", true],
  ] as const)("%s calls only its own export", async (method, expected, raw, withIdentity) => {
    const { bridge, exports } = await arenaFixture();
    const reply = withIdentity
      ? bridge[method](new Uint8Array([1, 2, 3]), "00000000-0000-4000-8000-000000000678")
      : bridge[method](new Uint8Array([1, 2, 3]));
    expect(reply.status).toBe("ok");
    expect(exports[expected]).toHaveBeenCalledOnce();
    expect(exports[raw]).not.toHaveBeenCalled();
  });

  it.each([
    ["inspectProjectWorkingSize", false],
    ["openProjectWorkingSize", true],
    ["openLocalDocumentWorkingSize", true],
    ["openPortableRoWorkingSize", true],
  ] as const)("%s refuses a too-large input before any export", async (method, withIdentity) => {
    const { bridge, exports, projectReserve } = await arenaFixture();
    const oversized = { byteLength: 64 * 1024 * 1024 + 1 } as unknown as Uint8Array;
    const reply = withIdentity ? bridge[method](oversized, "occ") : bridge[method](oversized);
    expect(reply).toMatchObject({ status: "error", error: { code: "request_too_large" } });
    expect(projectReserve).not.toHaveBeenCalled();
    for (const name of [
      "tachiko_designer_project_inspect_working_size",
      "tachiko_designer_project_open_working_size",
      "tachiko_designer_project_open_local_document_working_size",
      "tachiko_designer_portable_ro_open_working_size",
    ] as const) {
      expect(exports[name]).not.toHaveBeenCalled();
    }
  });
});

describe("blank workbook WASM transport", () => {
  it("serializes both requests and preserves headerless and Auto projections", async () => {
    const collection = {id: "s", key: "sheet", display_name: "Sheet 1", headerless: true, data_start_row: 1, entity_count: 0};
    const payload = {profile: "working_size", bootstrap: {collections: [collection]}, window: {collection, columns: [], rows: []}};
    const {bridge, memory, reserve} = await fixture(0, 0, "opened_window", payload);
    const request = {type: "new_blank_workbook", occurrence_id: "o", profile: "working_size"} as const;
    expect(bridge.request(request)).toEqual({status: "ok", response: {type: "opened_window", payload}});
    const length = reserve.mock.calls.at(-1)![0] as number;
    expect(JSON.parse(new TextDecoder().decode(new Uint8Array(memory.buffer, 0, length)))).toEqual(request);

    const publication = {base_revision: "resident/0", resulting_revision: "resident/1", changed: [
      {target: {entity: "r", field: "a"}, editable_scalar: "auto", stored: {kind: "number", value: 120}},
    ]};
    const writing = await fixture(0, 0, "published", publication);
    const write = {type: "write_cell_at", expected_revision: "resident/0", collection: "sheet", row: 1, column: 1, input: {kind: "auto", input: "120"}} as const;
    expect(writing.bridge.request(write)).toEqual({status: "ok", response: {type: "published", payload: publication}});
    const written = writing.reserve.mock.calls.at(-1)![0] as number;
    expect(JSON.parse(new TextDecoder().decode(new Uint8Array(writing.memory.buffer, 0, written)))).toEqual(write);
  });
});
