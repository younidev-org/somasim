// Keep Monaco mounted between workspace tabs to preserve the document and its undo history.
import { useEffect, useRef } from "react";
import * as monaco from "monaco-editor/esm/vs/editor/editor.api";
import "monaco-editor/esm/vs/editor/contrib/hover/browser/hoverContribution.js";
import "monaco-editor/esm/vs/editor/contrib/suggest/browser/suggestController.js";
import { applyMarkers } from "./SomaLanguage";
import { ModelOutline } from "./ModelOutline";
import "./SomaTheme";
import type { SourceIssue, Theme } from "../types";

export default function ProjectEditor({ source, onChange, issues, theme, readOnly, outlineOpen }: {
  source: string;
  onChange: (source: string) => void;
  issues: SourceIssue[];
  theme: Theme;
  readOnly: boolean;
  outlineOpen: boolean;
}) {
  const host = useRef<HTMLDivElement>(null);
  const editor = useRef<monaco.editor.IStandaloneCodeEditor>();
  const change = useRef(onChange);
  const loading = useRef(false);

  useEffect(() => { change.current = onChange; }, [onChange]);
  useEffect(() => {
    if (!host.current) return;
    const instance = monaco.editor.create(host.current, {
      language: "soma", ariaLabel: "Soma source", automaticLayout: true,
      minimap: { enabled: false }, scrollBeyondLastLine: false, tabSize: 4,
      insertSpaces: true, renderValidationDecorations: "on",
      wordBasedSuggestions: "off", quickSuggestions: { other: "on", comments: "off", strings: "off" },
      fontFamily: '"DejaVu Sans Mono", ui-monospace, monospace',
      fontSize: 14, lineHeight: 23, padding: { top: 10, bottom: 10 },
      lineNumbersMinChars: 3, renderLineHighlight: "all",
    });
    editor.current = instance;
    const listener = instance.onDidChangeModelContent(() => {
      if (!loading.current) change.current(instance.getModel()!.getValue(undefined, true));
    });
    return () => {
      listener.dispose();
      instance.dispose();
    };
  }, []);

  useEffect(() => {
    const model = editor.current?.getModel();
    if (!model) return;
    // A replacement comes from opening a document, not from the user's typing.
    const comparable = source.replace(/\r\n|\r|\n/g, model.getEOL());
    if (model.getValue(undefined, true) !== comparable) {
      loading.current = true;
      model.setValue(source);
      loading.current = false;
    }
    applyMarkers(model, source, issues);
  }, [issues, source]);
  useEffect(() => { editor.current?.updateOptions({ readOnly }); }, [readOnly]);
  useEffect(() => { monaco.editor.setTheme(`soma-${theme}`); }, [theme]);

  return <div className={`editor-body${outlineOpen ? " with-outline" : ""}`}>
    <div ref={host} className="soma-editor" />
    <ModelOutline source={source} visible={outlineOpen} onJump={(lineNumber, column) => {
      const instance = editor.current;
      if (!instance) return;
      instance.setPosition({ lineNumber, column });
      instance.revealLineInCenter(lineNumber);
      instance.focus();
    }} />
  </div>;
}
