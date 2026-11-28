// Index authored block headers so navigation also works while a draft is incomplete.
import { useMemo, useState } from "react";
import { Icon } from "../Icon";

interface Entry {
  label: string;
  line: number;
  column: number;
  children: Entry[];
}

function indexBlocks(source: string) {
  const entries: Entry[] = [];
  const parents: Entry[] = [];
  source.replace(/^\uFEFF/, "").split(/\r\n?|\n/).forEach((text, index) => {
    const header = /^([ \t]*)([A-Z][^#]*?):[ \t]*(?:#.*)?$/.exec(text);
    if (!header) return;
    const [, indent, label] = header;
    const entry: Entry = { label: label.trimEnd(), line: index + 1, column: indent.length + 1, children: [] };
    while (parents.length && parents.at(-1)!.column >= entry.column) parents.pop();
    (parents.at(-1)?.children ?? entries).push(entry);
    parents.push(entry);
  });
  return entries;
}

// Keep a match's ancestors visible so repeated rule names retain their context.
function filterBlocks(entries: Entry[], query: string): Entry[] {
  return entries.flatMap(entry => {
    if (entry.label.toLowerCase().includes(query)) return [entry];
    const children = filterBlocks(entry.children, query);
    return children.length ? [{ ...entry, children }] : [];
  });
}

function OutlineRow({ entry, filtering, jump }: { entry: Entry; filtering: boolean; jump: (entry: Entry) => void }) {
  const [expanded, setExpanded] = useState(true);
  const open = filtering || expanded;
  return <li>
    <div className="outline-row">
      {entry.children.length > 0 ? <button type="button" className="outline-toggle" aria-expanded={open}
        aria-label={`${open ? "Collapse" : "Expand"} ${entry.label}`} disabled={filtering}
        onClick={() => setExpanded(!expanded)}><Icon name={open ? "down" : "next"} /></button>
        : <span className="outline-spacer" />}
      <button type="button" className="outline-link" aria-label={entry.label} title={`${entry.label} · line ${entry.line}`}
        onClick={() => jump(entry)}><span>{entry.label}</span><small>{entry.line}</small></button>
    </div>
    {open && entry.children.length > 0 && <ul>
      {entry.children.map(child => <OutlineRow key={child.line} entry={child} filtering={filtering} jump={jump} />)}
    </ul>}
  </li>;
}

export function ModelOutline({ source, visible, onJump }: { source: string; visible: boolean; onJump: (line: number, column: number) => void }) {
  const [filter, setFilter] = useState("");
  const entries = useMemo(() => indexBlocks(source), [source]);
  const query = filter.trim().toLowerCase();
  const matches = query ? filterBlocks(entries, query) : entries;
  return <aside className="model-outline" id="model-outline" aria-labelledby="outline-heading" hidden={!visible}>
    <h2 className="pane-heading" id="outline-heading">Model outline</h2>
    <div className="outline-search">
      <input type="search" aria-label="Filter model outline" placeholder="Filter declarations" value={filter}
        onChange={event => setFilter(event.target.value)} />
    </div>
    {matches.length > 0 ? <ul>
      {matches.map(entry => <OutlineRow key={entry.line} entry={entry} filtering={!!query}
        jump={item => onJump(item.line, item.column)} />)}
    </ul> : <p className="no-samples">{query ? "No matching declarations." : "No declarations yet."}</p>}
  </aside>;
}
