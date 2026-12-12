// Own the authored buffer, its saved baseline, and validation against that exact text.
import { useCallback, useState } from "react";
import { studioApi } from "../studioApi";
import type { SourceIssue, Validation } from "../types";
import { examples } from "./examples";

const noIssues: SourceIssue[] = [];

interface ModelDocument {
  source: string;
  savedSource: string;
  path: string;
  exampleId: string;
}

export function useProject(reportError: (message: string) => void, reportNotice: (message: string) => void) {
  const [document, setDocument] = useState<ModelDocument>({ source: "", savedSource: "", path: "", exampleId: examples[0].id });
  const [validation, setValidation] = useState<Validation>();
  const [condition, setCondition] = useState("");
  const { source, savedSource, path, exampleId } = document;
  const dirty = source !== savedSource;
  const summary = validation?.status === "valid" ? validation : undefined;
  const validated = !!summary;
  const conditions = summary?.conditions ?? [];
  const issues = validation?.status === "invalid" ? validation.issues : noIssues;

  const loadDocument = useCallback((source: string, path: string, exampleId: string) => {
    setDocument({ source, savedSource: source, path, exampleId });
    setValidation(undefined);
    reportNotice("");
  }, [reportNotice]);

  const validate = useCallback(async (text: string, preferredCondition: string) => {
    setValidation(undefined);
    reportNotice("");
    const result = await studioApi.validate(text);
    setValidation(result);
    if (result.status === "invalid") {
      reportError(result.issues[0]?.message ?? "Invalid model.");
      return undefined;
    }
    const selected = result.conditions.includes(preferredCondition) ? preferredCondition : result.conditions[0];
    setCondition(selected);
    return selected;
  }, [reportError, reportNotice]);

  const loadExample = useCallback(async (id: string, preferredCondition: string) => {
    const text = await studioApi.example(id);
    loadDocument(text, "", id);
    await validate(text, preferredCondition);
  }, [loadDocument, validate]);

  function edit(source: string) {
    setDocument(previous => ({ ...previous, source }));
    setValidation(undefined);
    reportNotice("");
    reportError("");
  }

  async function open(path: string) {
    const text = await studioApi.openModel(path);
    loadDocument(text, path, "");
    return text;
  }

  async function create(path: string) {
    if (!path.endsWith(".somaproj")) throw new Error("Choose a .somaproj path for the new project.");
    const text = await studioApi.example(examples[0].id);
    await studioApi.saveCopy(path, text);
    loadDocument(text, path, "");
    return text;
  }

  async function save() {
    await studioApi.saveModel(path, source);
    setDocument(previous => ({ ...previous, savedSource: source }));
  }

  async function saveCopy(path: string) {
    await studioApi.saveCopy(path, source);
    setDocument(previous => ({ ...previous, path, savedSource: source, exampleId: "" }));
  }

  return {
    source, path, exampleId, dirty, condition, validated, summary, conditions, issues, setCondition,
    edit, loadExample, validate, open, create, save, saveCopy,
    canReplace: () => !dirty || window.confirm("Discard the unsaved changes to this model?"),
  };
}

export type ProjectState = ReturnType<typeof useProject>;
