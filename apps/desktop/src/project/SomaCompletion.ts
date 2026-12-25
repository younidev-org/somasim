// Suggest source forms from the executable Soma subset, even before a draft validates.
import sourceTokens from "../../../../crates/language/src/editor-tokens.json";

interface Token {
  label: string;
  detail: string;
}

// The Rust token table is the source of spellings and descriptions for the offline editor.
const tokens = new Map<string, Token>(
  sourceTokens.map(([key, label, detail]) => [key, { label, detail }]),
);

function token(key: string): Token {
  const value = tokens.get(key);
  if (!value) throw new Error(`Missing Soma token ${key}`);
  return value;
}

const word = (key: string) => token(key).label;
const colon = word("BLOCK_START");
const equals = word("ASSIGN");
const open = word("OPEN_BRACKET");
const close = word("CLOSE_BRACKET");
const comma = word("COMMA");
const argument = word("OPEN_PAREN");
const comment = word("COMMENT");
const endArgument = word("CLOSE_PAREN");
const helpBySpelling = new Map([...tokens.values()].map(item => [item.label, item.detail]));

export const somaCompletionTriggers = [word("DECIMAL_POINT"), word("BUILTIN_PREFIX"), argument, open, comma, word("SPACE")];

type Kind = "block" | "property" | "keyword" | "reference" | "function" | "value";

export interface SomaSuggestion extends Token {
  kind: Kind;
  insert: string;
}

type Entry = [string, Kind, string?];

const property = (...keys: string[]): Entry[] => keys.map(key => [key, "property", ` ${equals} `]);
const blocks = (...keys: string[]): Entry[] => keys.map(key => [key, "block", colon]);
const named = (...keys: string[]): Entry[] => keys.map(key => [key, "block", " "]);
const keywords = (...keys: string[]): Entry[] => keys.map(key => [key, "keyword", " "]);
const values = (...keys: string[]): Entry[] => keys.map(key => [key, "value"]);
const functions = (...keys: string[]): Entry[] => keys.map(key => [key, "function", argument]);

const root = [...blocks("PARAMETERS", "CONTROLS", "ENVIRONMENT", "EXPERIMENT", "MEASUREMENTS"), ...named("CELL", "AGENT", "POPULATION", "CONDITION", "FUNCTION", "FACTOR", "ENUM")];
const agent = [...property("DIAMETER", "MOVEMENT_PER_STEP", "ABSTRACT"), ...blocks("STATE"), ...named("RULE", "OVERRIDE")];
const actions: Entry[] = [["SELF", "reference", "."], ...keywords("SET", "TAKE", "RELEASE", "CAPTURE", "CREATE", "MOVE", "REMOVE"), ["RUPTURE", "keyword"] as Entry];
const guarded = [...keywords("WHEN"), ...actions];
const rule = [...guarded, ...keywords("CHANCE", "RATE")];
const expression = [...values("TRUE", "FALSE"), ...functions("MIN")];
const observation: Entry[] = [["SELF", "reference", "."], ["FIELD_ACCESS", "reference", "."], ["CONTROL_ACCESS", "reference", "."], ...expression, ...keywords("NOT"), ...values("AGE", "TIME_STEP"), ...functions("STATE", "FIELD", "GRADIENT", "NEAREST", "CONTAINED", "INSIDE")];

// Keep the offered forms aligned with the lowerer. Reserved grammar features such as Delivery stay out.
const body = new Map<string, Entry[]>(Object.entries({
  ENVIRONMENT: [...property("BOUNDS"), ...blocks("FIELDS"), ...named("FIELD", "REGION", "REGION_GROUP")],
  FUNCTION: keywords("RETURN"),
  FIELDS: property("RESOLUTION", "DIFFUSION", "DECAY", "BOUNDARY"),
  FIELD: property("RESOLUTION", "DIFFUSION", "DECAY", "BOUNDARY"),
  BOX: property("MIN", "MAX"),
  SPHERE: property("CENTER", "RADIUS"),
  CYLINDER: property("START", "END", "RADIUS"),
  CELL: [...agent, ...property("GROWTH", "DIVIDE_AT"), ...blocks("DIVISION", "CHEMOTAXIS", "INTERACTION", "DIVISION_TRANSITION"), ...named("FIELD_RULE", "FIELD_HAZARD")],
  AGENT: agent,
  POPULATION: property("COUNT", "CENTER", "RADIUS", "REGION"),
  EXPERIMENT: [...property("COMBINE", "SEED", "THREADS", "STEPS", "TIME_STEP", "SNAPSHOT_INTERVAL", "SNAPSHOT_CONTACTS"), ...blocks("SPHERICAL_MECHANICS")],
  SPHERICAL_MECHANICS: property("INTERACTION_MARGIN", "MAX_DISPLACEMENT"),
  CONDITION: [...blocks("INITIAL"), ...named("FOR", "SEED_POPULATION", "CONTROL")],
  FOR: [...property("INITIAL", "BOUNDARY"), ...named("IN")],
  IN: property("INITIAL", "SOURCE"),
  SEED_POPULATION: property("CENTER", "RADIUS"),
  MEASUREMENTS: keywords("COUNT", "MEAN"),
  DIVISION: property("DAUGHTER_TO_PARENT_RATIO", "AXIS"),
  CHEMOTAXIS: property("FIELD", "MOVEMENT_PER_STEP"),
  FIELD_RULE: property("CONSUME", "SECRETE", "ARREST_BELOW", "DIE_BELOW"),
  FIELD_HAZARD: property("SENSITIVITY"),
  INTERACTION: [...property("TARGET_TYPE", "TARGET_TYPES", "RADIUS", "KILL_PROBABILITY"), ...named("MODULATED_BY")],
  MODULATED_BY: property("GAIN", "MAX_MULTIPLIER"),
  DIVISION_TRANSITION: property("DAUGHTER_TYPE", "PROBABILITY"),
  RULE: [...blocks("OBSERVE"), ...named("ON"), ...rule],
  ON: [...blocks("OBSERVE"), ...rule],
  WHEN: rule,
  CHANCE: guarded,
  RATE: guarded,
}).map(([key, entries]) => [word(key), entries]));

interface Scope {
  key: string;
  name: string;
  indent: number;
  line: number;
}

const scopesForValues = new Set(["RULE", "ON", "WHEN", "CHANCE", "RATE", "OBSERVE"].map(word));
const typeWords = new Set(["CELL", "AGENT"].map(word));
const identifierAtStart = /^[a-z][a-z0-9_-]*/;
const wordAtEnd = /[@A-Za-z0-9_-]*$/;
const wordAtStart = /^[@A-Za-z0-9_-]*/;

const withoutComment = (line: string) => line.split(comment, 1)[0];

function scopeFor(text: string, indent: number, line: number): Scope {
  const head = text.slice(0, -colon.length).trimEnd();
  const [first, name = ""] = head.split(/\s+/);
  const shape = first === word("REGION") ? head.split(equals)[1]?.trim() : undefined;
  return { key: shape ?? (first === word("OVERRIDE") ? word("RULE") : first), name, indent, line };
}

function collectSource(lines: string[], row: number, before: string) {
  const declarations = new Map<string, Set<string>>();
  const states = new Map<string, Set<string>>();
  const enumMembers = new Map<string, Set<string>>();
  const parents = new Map<string, string>();
  const locals = new Map<number, Set<string>>();
  const scopes: Scope[] = [];
  let cursor: Scope[] = [];
  let prefix = before;
  let pending: { text: string; indent: number; line: number } | undefined;
  let brackets = 0;

  function record<K>(map: Map<K, Set<string>>, key: K, name: string) {
    if (!map.has(key)) map.set(key, new Set());
    map.get(key)!.add(name);
  }

  function visit(text: string, indent: number, index: number) {
    while (scopes.length && scopes.at(-1)!.indent >= indent) scopes.pop();
    if (text.endsWith(colon)) {
      const scope = scopeFor(text, indent, index);
      const [key, name, clause, parent] = text.slice(0, -colon.length).trimEnd().split(/\s+/);
      const header = text.slice(0, -colon.length).trimEnd();
      if (scopes.at(-1)?.key === word("FIELDS")) {
        scope.key = word("FIELD");
        if (key !== word("FIELD")) {
          for (const id of header.match(/[a-z][a-z0-9_-]*/g) ?? []) record(declarations, scope.key, id);
        }
      }
      if ([word("FIELD"), word("POPULATION")].includes(key) && name.startsWith(open)) {
        const group = header.split(open)[1]?.split(close)[0];
        for (const id of group.split(comma)) record(declarations, key, id.trim());
      }
      if (key === word("FUNCTION") && name) record(declarations, key, name.split(argument)[0]);
      if (key === word("FACTOR") && name) record(declarations, key, name);
      if (name && identifierAtStart.exec(name)?.[0] === name
        && (typeWords.has(key) || [word("CONDITION"), word("POPULATION"), word("FIELD"), word("REGION")].includes(key))) {
        record(declarations, typeWords.has(key) ? word("CELL") : key, name);
        if (typeWords.has(key) && clause === word("EXTENDS") && parent) parents.set(name, parent);
      }
      scopes.push(scope);
      return;
    }

    const parent = scopes.at(-1)?.key;
    const name = text.split(equals, 1)[0].trim();
    if (text.includes(equals) && name.startsWith(`${word("REGION_GROUP")} `)) {
      const id = name.slice(word("REGION_GROUP").length).trim();
      if (identifierAtStart.exec(id)?.[0] === id) record(declarations, word("REGION_GROUP"), id);
    }
    if (text.includes(equals) && name.startsWith(`${word("ENUM")} `)) {
      const id = name.slice(word("ENUM").length).trim();
      const members = text.split(open)[1]?.split(close)[0];
      if (identifierAtStart.exec(id)?.[0] === id && members) {
        for (const member of members.split(comma).map(member => member.trim())) {
          if (identifierAtStart.exec(member)?.[0] === member) record(enumMembers, id, member);
        }
      }
    }
    if (!text.includes(equals) || identifierAtStart.exec(name)?.[0] !== name) return;
    if (parent === word("PARAMETERS") || parent === word("CONTROLS")) record(declarations, parent, name);
    if (parent === word("STATE")) {
      const owner = scopes.find(scope => typeWords.has(scope.key));
      if (owner) record(states, owner.name, name);
    }
    if (parent === word("OBSERVE") && index < row) {
      const owner = scopes.find(scope => scope.key === word("RULE"));
      if (owner) record(locals, owner.line, name);
    }
  }

  for (const [index, raw] of lines.entries()) {
    if (index === row) {
      const indent = pending?.indent ?? before.search(/\S|$/);
      cursor = scopes.filter(scope => scope.indent < indent);
      prefix = pending ? `${pending.text} ${before.trimStart()}` : before;
    }
    const text = withoutComment(raw).trimEnd();
    if (!text.trim()) continue;
    if (index === row && (pending || text.includes(open)) && !text.includes(close)) {
      // A draft ending mid-list must not consume declarations farther down the file.
      pending = undefined;
      brackets = 0;
      continue;
    }
    pending ??= { text: "", indent: text.search(/\S/), line: index };
    pending.text += ` ${text.trimStart()}`;
    for (const char of text) {
      if (char === open) brackets++;
      if (char === close) brackets = Math.max(0, brackets - 1);
    }
    if (brackets) continue;
    visit(pending.text.trimStart(), pending.indent, pending.line);
    pending = undefined;
  }

  const owner = cursor.find(scope => typeWords.has(scope.key));
  const activeRule = cursor.find(scope => scope.key === word("RULE"));
  const stateNames = new Set<string>();
  const visited = new Set<string>();
  for (let name = owner?.name; name && !visited.has(name); name = parents.get(name)) {
    visited.add(name);
    for (const entry of states.get(name) ?? []) stateNames.add(entry);
  }
  return { prefix, cursor, declarations, enumMembers, stateNames, localNames: activeRule ? locals.get(activeRule.line) : undefined };
}

function staticSuggestions(entries: Entry[]): SomaSuggestion[] {
  return entries.map(([key, kind, suffix = ""]) => {
    const value = token(key);
    return { ...value, kind, insert: value.label + suffix };
  });
}

function references(names: Iterable<string> | undefined, detail: string): SomaSuggestion[] {
  return [...(names ?? [])].map(label => ({ label, detail, kind: "reference", insert: label }));
}

// Select a namespace at reference sites before falling back to property or expression suggestions.
function candidates(context: ReturnType<typeof collectSource>): SomaSuggestion[] {
  const { prefix, cursor, declarations, enumMembers, stateNames, localNames } = context;
  const parent = cursor.at(-1)?.key;
  const raw = prefix.trim();
  const text = parent === word("MEASUREMENTS")
    ? raw.replace(/^[a-z][a-z0-9_-]*\s*=\s*/, "")
    : raw;
  if (text.endsWith(colon)) return [];
  const parts = text.split(/\s+/);
  const [first = "", second, third] = parts;
  const last = parts.at(-1);
  const isRule = cursor.some(scope => scopesForValues.has(scope.key));
  const names = (key: string, detail: string) => references(declarations.get(word(key)), detail);
  const fields = () => names("FIELD", "Declared field");
  const regions = () => names("REGION", "Named region");
  const types = () => names("CELL", "Declared agent type");
  const conditions = () => names("CONDITION", "Declared condition").filter(item => item.label !== second);
  const populations = () => names("POPULATION", "Founder population");

  if (text.endsWith("field.")) return fields();
  if (text.endsWith("control.") || (first === word("CONTROL") && !second)) {
    return names("CONTROLS", "Run control");
  }
  if (text.endsWith("self.")) return references(stateNames, "Agent state");
  const qualifier = text.match(/(?:^|[^a-z0-9_-])([a-z][a-z0-9_-]*)\.$/)?.[1];
  if (qualifier && enumMembers.has(qualifier)) return references(enumMembers.get(qualifier), "Enum member");
  if (first === word("COMBINE") && text.includes(equals)) return names("FACTOR", "Experimental factor");
  if (parent === word("INITIAL") && !text.includes(equals)) return fields();
  if (!text && cursor.at(-2)?.key === word("FACTOR")) {
    return [...staticSuggestions([...values("DEFAULT_CHOICE"), ...blocks("INITIAL"), ...named("FOR", "SEED_POPULATION", "CONTROL")]), ...fields()];
  }
  if (first === word("CONDITION") && second) {
    if (third === word("EXTENDS")) return conditions();
    if (!third) return staticSuggestions(keywords("EXTENDS"));
  }
  if (typeWords.has(first) && second) {
    if (third === word("EXTENDS")) return types().filter(item => item.label !== second);
    if (!third) return staticSuggestions(keywords("EXTENDS"));
  }
  if (first === word("POPULATION") && second) {
    if (third === word("OF")) return types();
    if (!third) return staticSuggestions(keywords("OF"));
  }
  if (!second && ["FOR", "FIELD_RULE", "FIELD_HAZARD", "MODULATED_BY", "MEAN"].map(word).includes(first)) return fields();
  if (first === word("SEED_POPULATION") && !second) return populations();
  if (first === word("ON") && !second) return staticSuggestions(blocks("DIVISION", "CREATION", "RELEASE"));
  if (first === word("OVERRIDE") && !second) return staticSuggestions(named("RULE"));
  if (parent === word("FOR") && first === word("IN") && !text.includes(close)) {
    const used = text.split(open)[1]?.split(comma).map(name => name.trim());
    return used ? regions().filter(item => !used.includes(item.label)) : [...regions(), ...names("REGION_GROUP", "Region group")];
  }
  if (first === word("REGION") && parent === word("ENVIRONMENT") && text.includes(equals)) return staticSuggestions(blocks("BOX", "SPHERE", "CYLINDER"));
  if (parent === word("MEASUREMENTS")) {
    if (first === word("COUNT") && !second) return [...populations(), ...types()];
    if ([word("COUNT"), word("MEAN")].includes(first) && second && !third) return staticSuggestions(keywords("IN"));
    if (third === word("IN") && text.endsWith(word("IN"))) return first === word("COUNT")
      ? [...regions(), ...staticSuggestions([...values("ENVIRONMENT_SCOPE"), ...functions("CONTENTS")])] : regions();
  }

  const args = text.lastIndexOf(argument);
  if (args > text.lastIndexOf(endArgument)) {
    const query = text.slice(0, args).match(/[A-Za-z]+$/)?.[0];
    if (query === word("STATE")) return references(stateNames, "Agent state");
    if (query === word("FIELD") || query === word("GRADIENT") || query === word("GRADIENT_CALL")) return fields();
    if (query === word("CONTENTS") || query === word("CONTAINED") || query === word("INSIDE")) return types();
    if (query === word("NEAREST")) {
      const selector = text.slice(args + argument.length).trimStart();
      const remainder = selector.startsWith(open) ? selector.slice(selector.indexOf(close) + close.length) : selector;
      if ((selector.startsWith(open) && !selector.includes(close)) || !remainder.includes(comma)) return types();
    }
  }

  if (text.includes(equals)) {
    if ((parent === word("FIELD") || parent === word("FIELDS")) && first === word("BOUNDARY")) return staticSuggestions(values("FIXED_CONCENTRATION", "ZERO_FLUX"));
    if (first === word("REGION") && parent === word("POPULATION")) return regions();
    if (first === word("FIELD") && parent === word("CHEMOTAXIS")) return fields();
    if (["TARGET_TYPE", "TARGET_TYPES", "DAUGHTER_TYPE"].map(word).includes(first)) return types();
  }

  if (first === word("SET") && !text.includes(equals)) return staticSuggestions(functions("STATE"));
  if ((first === word("TAKE") && last === word("FROM")) || (first === word("RELEASE") && last === word("OF_FIELD"))) return fields();
  if (first === word("TAKE") && last === word("INTO")) return staticSuggestions(functions("STATE"));
  if (first === word("CREATE") && !second) return types();

  if (!text) {
    if (!parent) return staticSuggestions(root);
    if (parent === word("WHEN") && cursor.some(scope => scope.key === word("CHANCE") || scope.key === word("RATE"))) return staticSuggestions(guarded);
    return staticSuggestions(body.get(parent) ?? []);
  }
  if (text.includes(equals) || isRule || first === word("RETURN") || parts.includes(word("WHERE"))) {
    return [...staticSuggestions(isRule || parent === word("MEASUREMENTS") ? observation : expression),
      ...names("FUNCTION", "Model function").map(item => ({ ...item, insert: item.label + argument })),
      ...names("PARAMETERS", "Model parameter"), ...references(localNames, "Rule observation")];
  }
  return [];
}

function wordRange(line: string, column: number) {
  const before = line.slice(0, column);
  const after = line.slice(column);
  const left = before.match(wordAtEnd)![0];
  const right = after.match(wordAtStart)![0];
  return { start: column - left.length, end: column + right.length };
}

/** Look up built-in documentation at the caret without running model validation. */
export function describeSomaToken(line: string, column: number) {
  const { start, end } = wordRange(line, column);
  const spelling = line.slice(start, end);
  if (!/^[A-Za-z@]/.test(spelling) || line.slice(0, column).includes(comment)) return;
  const detail = helpBySpelling.get(spelling);
  if (detail) return { start, end, detail };
}

/** Return UTF-16 replacement columns and suggestions for a possibly incomplete model. */
export function completeSoma(lines: string[], line: number, column: number) {
  const current = lines[line] ?? "";
  const { start, end } = wordRange(current, column);
  if (current.slice(0, column).includes(comment)) return { start, end, suggestions: [] };
  const context = collectSource(lines, line, current.slice(0, start));
  // Leave punctuation already present after the replacement range intact.
  const following = current.slice(end);
  const suggestions = candidates(context).map(item => {
    const suffix = item.insert.slice(item.label.length);
    const alreadyThere = suffix === " " ? /^\s/.test(following)
      : suffix && following.trimStart().startsWith(suffix.trim());
    return alreadyThere ? { ...item, insert: item.label } : item;
  });
  return { start, end, suggestions };
}
