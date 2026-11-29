// From packages/browser-client: node scripts/working-size-perf.mjs BASE.wasm CANDIDATE.wasm
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { chromium } from "@playwright/test";
import { projectTransferFromEntries } from "../src/host/project-transfer.ts";

const rowCount = 10_000;
const schemaId = "10000000-0000-4000-8000-000000000001";
const quantity = 1;
const fields = ["text", "number", "number", "date", "boolean", "text", "number", "number", "number", "number"]
  .map((type, i) => ({
    id: `10000000-0000-4000-8000-${String(i + 101).padStart(12, "0")}`,
    key: `column_${i}`, field_type: { type }, required: false, constraint: { type: "none" },
  }));
const shards = Object.fromEntries([..."0123456789abcdef"].map(key => [key, ""]));
const number = value => ({ kind: "number", value });
const text = value => ({ kind: "text", value });
const json = value => JSON.stringify(value, null, 2) + "\n";
const entry = ([path, contents]) => ({ path, bytes: new TextEncoder().encode(contents).buffer });

for (let i = 0; i < rowCount; i++) {
  const id = `40000000-0000-4000-8000-${String(i + 1).padStart(12, "0")}`;
  const ref = index => ({ op: "reference", args: { entity: id, field: fields[index].id } });
  const add = (left, right) => ({
    kind: "formula", value: { op: "add", args: { left: ref(left), right: ref(right) } },
  });
  const values = [text(`Row ${i + 1}`), number(i + 1), number(2), { kind: "date", value: "2026-10-20" },
    { kind: "boolean", value: true }, text("Filled"), number(3), add(1, 1), add(1, 2), add(2, 6)];
  shards[createHash("sha256").update(id).digest("hex")[0]] += JSON.stringify({
    id, key: `r${String(i).padStart(5, "0")}`, schema: schemaId,
    fields: Object.fromEntries(fields.map(({ id: field }, index) => [field, values[index]])),
  }) + "\n";
}
const entries = [
  ["manifest.json", json({
    format: "tachiko.roproj", format_version: 3,
    document: { id: "50000000-0000-4000-8000-000000000001", title: "Sheet J4 Catalog Sales" },
  })],
  ["schemas.json", json([{ id: schemaId, key: "sales", fields }])],
  ["definitions.json", "[]\n"],
  ...Object.entries(shards).map(([key, contents]) => [`entities/${key}.jsonl`, contents]),
];
const project = Buffer.from(projectTransferFromEntries(entries.map(entry))).toString("base64");

const paths = process.argv.slice(2);
assert.equal(paths.length, 2, "pass the base and candidate release WASM files");
const browser = await chromium.launch({ headless: true });
try {
  for (const path of paths) {
    const module = (await readFile(path)).toString("base64");
    const page = await browser.newPage();
    const measures = await page.evaluate(async ({ project, module, rowCount, fields, quantity }) => {
      const bytes = base64 => Uint8Array.from(atob(base64), char => char.charCodeAt(0));
      const { instance: { exports: wasm } } = await WebAssembly.instantiate(bytes(module), {});
      const encoder = new TextEncoder();
      const decoder = new TextDecoder();
      const invoke = (name, put) => {
        const start = performance.now();
        for (const [arena, data] of put) {
          const pointer = wasm[`tachiko_designer_${arena}_reserve`](data.length);
          new Uint8Array(wasm.memory.buffer, pointer, data.length).set(data);
        }
        wasm[`tachiko_designer_${name}`]();
        const elapsed = performance.now() - start;
        const reply = JSON.parse(decoder.decode(new Uint8Array(wasm.memory.buffer,
          wasm.tachiko_designer_response_ptr(), wasm.tachiko_designer_response_len())));
        if (reply.status !== "ok") throw new Error(JSON.stringify(reply.error));
        return [elapsed, reply.response.payload];
      };
      const request = input => invoke("request_run", [["request", encoder.encode(JSON.stringify(input))]]);
      const source = bytes(project);
      const results = [];
      for (let run = 0; run < 5; run++) {
        const occurrenceId = `00000000-0000-4000-8000-00000000000${run + 1}`;
        const [load, opened] = invoke("project_open_working_size", [
          ["project", source],
          ["request", encoder.encode(occurrenceId)],
        ]);
        let revision = opened.bootstrap.revision;
        const collection = opened.bootstrap.default_collection;
        const window = (start, count) => request({
          type: "query_table_window", expected_revision: revision, collection, start, count, display: count > 0,
        });
        let read = 0;
        let last;
        for (let start = 0; start < rowCount; start += 250) {
          const [elapsed, result] = window(start, 250);
          if (result.rows.length !== 250 || result.revision !== revision) throw new Error("incomplete window");
          const offset = start + 1;
          for (const [i, row] of result.rows.entries()) {
            const input = offset + i;
            const values = row.fields.map(field => field.calculated?.value ?? field.stored?.value);
            if (values[quantity] !== input || values[7] !== input * 2 ||
                values[8] !== input + 2 || values[9] !== 5) throw new Error(`wrong row ${input}`);
          }
          read += elapsed;
          last = result;
        }
        const editedRow = last.rows.at(-1);
        const target = editedRow.fields[quantity].target;
        const [edit, published] = request({
          type: "edit_scalar", expected_revision: revision, target, input: { kind: "number", input: "7" },
        });
        if (published.base_revision !== revision || published.resulting_revision === revision) {
          throw new Error("invalid edit publication");
        }
        revision = published.resulting_revision;
        const [firstRead, footer] = window(0, 0);
        const [bootstrap, metadata] = request({ type: "bootstrap", occurrence_id: occurrenceId });
        const sum = rowCount * (rowCount + 1) / 2 + 7 - rowCount;
        for (const [index, expected] of [[1, sum], [2, rowCount * 2], [6, rowCount * 3],
          [7, sum * 2], [8, sum + rowCount * 2], [9, rowCount * 5]]) {
          if (footer.column_totals[fields[index].id] !== expected) throw new Error(`wrong total for ${index}`);
        }
        if (footer.revision !== revision || footer.rows.length || metadata.revision !== revision) {
          throw new Error("post-edit read does not match publication");
        }
        results.push({ load, read, loadAndRead: load + read, edit, firstRead, editAndRead: edit + firstRead, bootstrap });
      }
      return results;
    }, { project, module, rowCount, fields, quantity });
    const median = Object.fromEntries(Object.keys(measures[0]).map(key => [
      key, Number(measures.map(run => run[key]).sort((a, b) => a - b)[2].toFixed(2)),
    ]));
    console.log(JSON.stringify({ path, runs: measures.length, medianMs: median, samples: measures }));
    await page.close();
  }
} finally {
  await browser.close();
}
