// Exercise the same offline completion engine that Monaco calls for drafts.
import assert from "node:assert/strict";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const server = await createServer({
  root: fileURLToPath(new URL("../", import.meta.url)),
  server: { middlewareMode: true, ws: false, watch: null },
  optimizeDeps: { noDiscovery: true, include: [] },
});

try {
  const { completeSoma, describeSomaToken } = await server.ssrLoadModule("/src/project/SomaCompletion.ts");
  const complete = draft => {
    const lines = draft.split("\n");
    const row = lines.findIndex(line => line.includes("|"));
    const column = lines[row].indexOf("|");
    lines[row] = lines[row].replace("|", "");
    return completeSoma(lines, row, column);
  };
  const labels = draft => complete(draft).suggestions.map(item => item.label);

  await test("matches the enclosing block and preserves existing punctuation", () => {
    const { start, end, suggestions } = complete("CELL founder:\n    Gro|wth = 1 um3/min");
    assert.deepEqual([start, end], [4, 10]);
    assert.equal(suggestions.find(item => item.label === "Growth")?.insert, "Growth");
    assert.equal(suggestions.find(item => item.label === "DivideAt")?.insert, "DivideAt");
    assert.equal(suggestions.some(item => item.label === "Threads"), false);
    assert.equal(complete("EXPERIMENT:\n    Th|").suggestions.find(item => item.label === "Threads")?.insert, "Threads = ");
    assert.deepEqual(labels("ENVIRONMENT:\n    Field oxygen:\n        Boundary = @Z|"), ["@FixedConcentration", "@ZeroFlux"]);
    assert.equal(labels("EXPERIMENT:\n    |").includes("Delivery"), false);
  });

  await test("suggests forward references of the right kind in incomplete headers", () => {
    const declarations = "\nENVIRONMENT:\n    Field oxygen:\n        Resolution = 5\n    Region tissue = Box:\n        Min = [0,0,0] um\n    Region inlet = Sphere:\n        Radius = 1 um\nCELL founder:\n    Diameter = 8 um\nCONDITION baseline:\n    For oxygen:\n        Initial = 1 uM";
    assert.deepEqual(labels("POPULATION colony OF f|" + declarations), ["founder"]);
    assert.deepEqual(labels("CONDITION reduced EXTENDS b|" + declarations), ["baseline"]);
    assert.deepEqual(labels("CONDITION reduced:\n    For o|" + declarations), ["oxygen"]);
    assert.deepEqual(labels("CONDITION reduced:\n    For oxygen:\n        In [tissue, i|" + declarations), ["inlet"]);
    assert.deepEqual(labels("CONDITION reduced:\n    For oxygen:\n        In [tissue,\n            i|]:" + declarations), ["inlet"]);
  });

  await test("completes grouped declarations, members, functions and factors", () => {
    const source = "ENVIRONMENT:\n    Fields:\n        [a, b]:\n            Resolution = 5\nPOPULATION [east, west] OF c:\n    Count = 2\nFUNCTION half(x):\n    return x / 2\nFACTOR layout:\n    center:\n        Default\n";
    assert.deepEqual(labels(source + "CONDITION base:\n    Initial:\n        |"), ["a", "b"]);
    assert.deepEqual(labels(source + "CONDITION base:\n    SeedPopulation |"), ["east", "west"]);
    assert.deepEqual(labels(source + "EXPERIMENT:\n    Combine = |"), ["layout"]);
    const actor = source + "CELL c:\n    State:\n        signal = 0 uM\n    Rule sense:\n        ";
    assert.deepEqual(labels(actor + "self.|"), ["signal"]);
    assert.deepEqual(labels(actor + "self.signal = field.|"), ["a", "b"]);
    assert.ok(labels(actor + "self.signal = |").includes("half"));
  });

  await test("uses shared Rust documentation for built-ins and skips commented words", () => {
    const help = describeSomaToken("Boundary = @ZeroFlux", 15);
    assert.equal(help.detail, "Selects a boundary with no transport across the domain wall.");
    assert.deepEqual([help.start, help.end], [11, 20]);
    assert.equal(describeSomaToken("# Boundary = @ZeroFlux", 17), undefined);
  });

  await test("keeps state and observations scoped to the current rule and its type", () => {
    const base = "AGENT base:\n    State:\n        inherited = false\nCELL founder EXTENDS base:\n    State:\n        active = false\n    Rule sense:\n        Observe:\n            local_signal = Field(oxygen)\n        When local_signal > 1 uM:\n            ";
    assert.deepEqual(labels(base + "Set State(ac|) = true"), ["active", "inherited"]);
    assert.ok(labels(base + "Set State(active) = lo|").includes("local_signal"));
    assert.equal(labels(base + "Set State(active) = # lo|").length, 0);
    assert.equal(labels(base + "Remove\n    Rule another:\n        When lo|").includes("local_signal"), false);
  });
} finally {
  await server.close();
}
