// Highlight Soma's source conventions and map shared validation ranges to Monaco coordinates.
import * as monaco from "monaco-editor/esm/vs/editor/editor.api";
import EditorWorker from "monaco-editor/esm/vs/editor/editor.worker?worker";
import type { SourceIssue } from "../types";

const browser = globalThis as typeof globalThis & { MonacoEnvironment?: monaco.Environment };
browser.MonacoEnvironment = { getWorker: () => new EditorWorker() };

const language = "soma";
monaco.languages.register({ id: language, extensions: [".soma"], aliases: ["Soma"] });
monaco.languages.setLanguageConfiguration(language, {
  comments: { lineComment: "#" },
  brackets: [["[", "]"], ["(", ")"]],
  autoClosingPairs: [{ open: "[", close: "]" }, { open: "(", close: ")" }],
  folding: { offSide: true },
});

// Match unit spellings only after quantities so declared identifiers keep their own color.
const number = "[+-]?(?:\\d+(?:\\.\\d+)?|\\.\\d+)(?:[eE][+-]?\\d+)?";
const unitFactor = "(?:(?:da|[QRYZEPTGMkhdcmuµnpfazyrq])?(?:mol|[mLMNs])|min|[hd])(?:[1-9][0-9]*)?";
const unitProduct = unitFactor + "(?:\\*" + unitFactor + ")*";
const denominator = "(?:" + unitFactor + "|\\(" + unitProduct + "\\))";
const unitEnd = "(?![A-Za-z0-9_µ-])";
const measuredUnit = "(" + unitProduct + "(?:/" + denominator + ")?)" + unitEnd;
monaco.languages.setMonarchTokensProvider(language, {
  defaultToken: "",
  tokenizer: {
    root: [
      [/#.*$/, "comment"],
      [new RegExp("(" + number + ")([ \\t]+)(1/" + denominator + ")" + unitEnd), ["number", "", "unit"]],
      [new RegExp("(" + number + ")([ \\t]*)" + measuredUnit), ["number", "", "unit"]],
      [new RegExp("(\\])([ \\t]*)" + measuredUnit), ["@brackets", "", "unit"]],
      [new RegExp(number), "number"],
      [/@[A-Z][A-Za-z0-9]*/, "constant"],
      [/[A-Z][A-Z0-9_]*\b/, "keyword"],
      [/[A-Z][A-Za-z0-9]*(?=[ \t]*=(?!=))/, "property"],
      [/[A-Z][A-Za-z0-9]*/, "statement"],
      [/(?:true|false|exists)(?![a-z0-9_-])/, "constant"],
      [/[a-z][a-z0-9_-]*/, "identifier"],
      [/[\[\]()]/, "@brackets"],
      [/[,:=<>!+*/-]/, "delimiter"],
    ],
  },
});

export function applyMarkers(model: monaco.editor.ITextModel, source: string, issues: SourceIssue[]) {
  const bytes = new TextEncoder().encode(source);
  const decoder = new TextDecoder("utf-8", { ignoreBOM: true });
  // Monaco can normalize line endings, so measure the line and UTF-16 column separately.
  const position = (offset: number) => {
    const lines = decoder.decode(bytes.subarray(0, offset)).replace(/^\uFEFF/, "").split(/\r\n|\r|\n/);
    return { lineNumber: lines.length, column: lines.at(-1)!.length + 1 };
  };
  const range = ({ start, end }: SourceIssue["span"]) => {
    const from = position(start);
    const to = position(end);
    return {
      startLineNumber: from.lineNumber, startColumn: from.column,
      endLineNumber: to.lineNumber, endColumn: to.column,
    };
  };
  monaco.editor.setModelMarkers(model, language, issues.map(issue => ({
    ...range(issue.span),
    code: issue.code,
    source: "Soma",
    severity: monaco.MarkerSeverity.Error,
    message: issue.help ? `${issue.message}\n${issue.help}` : issue.message,
    relatedInformation: issue.related.map(related => ({
      ...range(related.span),
      resource: model.uri,
      message: related.label,
    })),
  })));
}
