// Keep syntax roles distinct while matching Studio's light and dark workspaces.
import { editor } from "monaco-editor/esm/vs/editor/editor.api";

editor.defineTheme("soma-dark", {
  base: "vs-dark",
  inherit: true,
  rules: [
    { token: "keyword", foreground: "C7ABFF", fontStyle: "bold" },
    { token: "statement", foreground: "B7A0E7" },
    { token: "property", foreground: "8EC5F4" },
    { token: "identifier", foreground: "E0E7EF" },
    { token: "number", foreground: "F5BF83" },
    { token: "unit", foreground: "79D9C4" },
    { token: "constant", foreground: "F0A3C6" },
    { token: "delimiter", foreground: "9BA9BA" },
    { token: "comment", foreground: "97A7B8", fontStyle: "italic" },
  ],
  colors: {
    "editor.background": "#151D25",
    "editor.foreground": "#E0E7EF",
    "editorLineNumber.foreground": "#8092A5",
    "editorLineNumber.activeForeground": "#D4E1EF",
    "editor.lineHighlightBackground": "#1E2A36",
    "editor.selectionBackground": "#345474",
    "editor.inactiveSelectionBackground": "#293C50",
    "editorCursor.foreground": "#8EC5F4",
    "editorIndentGuide.background1": "#344351",
    "editorIndentGuide.activeBackground1": "#627A91",
    "editorBracketHighlight.foreground1": "#9BA9BA",
    "editorBracketHighlight.foreground2": "#C7ABFF",
  },
});

editor.defineTheme("soma-light", {
  base: "vs",
  inherit: true,
  rules: [
    { token: "keyword", foreground: "6636A1", fontStyle: "bold" },
    { token: "statement", foreground: "684A96" },
    { token: "property", foreground: "205F98" },
    { token: "identifier", foreground: "1C2530" },
    { token: "number", foreground: "8B450B" },
    { token: "unit", foreground: "00695B" },
    { token: "constant", foreground: "992951" },
    { token: "delimiter", foreground: "516273" },
    { token: "comment", foreground: "55677A", fontStyle: "italic" },
  ],
  colors: {
    "editor.background": "#FAFBFC",
    "editor.foreground": "#1C2530",
    "editorLineNumber.foreground": "#65798C",
    "editorLineNumber.activeForeground": "#214F7F",
    "editor.lineHighlightBackground": "#EDF2F7",
    "editor.selectionBackground": "#CBDFF4",
    "editor.inactiveSelectionBackground": "#DFE9F4",
    "editorCursor.foreground": "#205F98",
    "editorIndentGuide.background1": "#D6DFE9",
    "editorIndentGuide.activeBackground1": "#91A4B7",
    "editorBracketHighlight.foreground1": "#516273",
    "editorBracketHighlight.foreground2": "#6636A1",
  },
});
