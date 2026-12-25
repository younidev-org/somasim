//! Expand compact declarations before name resolution. Keep each property's authored
//! span so unit and reference errors still point at the editable source.
use super::{Section, at, condition, keyword, name, named, unique, value};
use crate::{
    Diagnostic,
    ast::{Body, Node},
    syntax::word,
};
use std::collections::HashMap;

fn names<'a>(node: &Node, text: &'a str) -> Result<Vec<&'a str>, Diagnostic> {
    let Some(list) = text.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
        return Ok(vec![name(node, text)?]);
    };
    list.split(',').map(|s| name(node, s.trim())).collect()
}

pub(super) fn list<'a>(node: &Node, text: &'a str) -> Result<Vec<&'a str>, Diagnostic> {
    if !text.starts_with('[') || !text.ends_with(']') {
        return Err(at(
            node,
            "INVALID_LIST",
            "expected a bracketed list of names",
        ));
    }
    names(node, text)
}

fn block(node: &Node, head: String, items: Vec<Node>) -> Node {
    Node {
        span: node.span.clone(),
        head,
        body: Body::Block(items),
    }
}

// Bound the total copying introduced by groups and Cartesian products.
const MAX_EXPANDED_ITEMS: usize = 100_000;

fn charge(budget: &mut usize, node: &Node, items: &[Node]) -> Result<(), Diagnostic> {
    *budget = budget
        .checked_sub(1)
        .ok_or_else(|| at(node, "EXPANSION_LIMIT", "too many expanded declarations"))?;
    for child in items {
        charge(
            budget,
            node,
            match &child.body {
                Body::Block(n) => n,
                _ => &[],
            },
        )?;
    }
    Ok(())
}

fn fields(node: &Node, output: &mut Vec<Node>, budget: &mut usize) -> Result<(), Diagnostic> {
    let grouped = node.head == word::FIELDS;
    let mut defaults = Vec::new();
    let mut seen = HashMap::new();
    let items = if grouped {
        Section::body(node)?
    } else {
        std::slice::from_ref(node)
    };
    for item in items {
        if grouped && matches!(item.body, Body::Value(..)) {
            unique(item, &mut seen, &item.head)?;
            defaults.push(item);
        }
    }
    if defaults.len() == items.len() {
        return Err(at(
            node,
            "EMPTY_FIELDS",
            "expected at least one named field",
        ));
    }
    for item in items {
        if grouped && matches!(item.body, Body::Value(..)) {
            continue;
        }
        let text = if keyword(item) == word::FIELD {
            item.head[word::FIELD.len()..].trim()
        } else {
            &item.head
        };
        let overrides = Section::body(item)?;
        let mut properties: Vec<_> = defaults
            .iter()
            .filter(|d| !overrides.iter().any(|o| o.head == d.head))
            .map(|d| (*d).clone())
            .collect();
        properties.extend_from_slice(overrides);
        for id in names(item, text)? {
            charge(budget, item, &properties)?;
            output.push(block(
                item,
                format!("{} {id}", word::FIELD),
                properties.clone(),
            ));
        }
    }
    Ok(())
}

// Merge compact entries with regional For blocks. Duplicate Initial values are
// deliberately retained for the ordinary duplicate-property diagnostic.
fn settings(items: &[Node], choice: bool, budget: &mut usize) -> Result<Vec<Node>, Diagnostic> {
    let mut output = Vec::new();
    let mut initial = Vec::new();
    let mut supplies = HashMap::new();
    for item in items {
        if item.head == word::INITIAL {
            initial.extend(Section::body(item)?);
        } else if choice && keyword(item) != word::CONTROL && matches!(item.body, Body::Value(..)) {
            initial.push(item);
        } else if choice
            && items.len() == 1
            && item.head == word::DEFAULT_CHOICE
            && matches!(item.body, Body::Statement)
        {
            continue;
        } else {
            if keyword(item) == word::FOR {
                supplies.insert(named(item)?, output.len());
            }
            output.push(item.clone());
        }
    }
    for item in initial {
        let (text, span) = value(item)?;
        for id in names(item, &item.head)? {
            charge(budget, item, &[])?;
            let property = Node {
                head: word::INITIAL.into(),
                span: item.span.clone(),
                body: Body::Value(text.into(), span.clone()),
            };
            if let Some(&slot) = supplies.get(id) {
                let existing = &mut output[slot];
                if let Body::Block(children) = &mut existing.body {
                    children.push(property);
                } else {
                    return Err(at(existing, "EXPECTED_BLOCK", "expected a For block"));
                }
            } else {
                supplies.insert(id, output.len());
                output.push(block(item, format!("{} {id}", word::FOR), vec![property]));
            }
        }
    }
    Ok(output)
}

pub(super) fn expand(nodes: Vec<Node>) -> Result<(Vec<Node>, bool), Diagnostic> {
    let mut budget = MAX_EXPANDED_ITEMS;
    let mut output = Vec::new();
    let mut factors = HashMap::new();
    let mut combine = None;
    for mut node in nodes {
        match keyword(&node) {
            word::ENVIRONMENT if node.head == word::ENVIRONMENT => {
                let mut children = Vec::new();
                for item in Section::body(&node)? {
                    if item.head == word::FIELDS
                        || (keyword(item) == word::FIELD && item.head.contains('['))
                    {
                        fields(item, &mut children, &mut budget)?;
                    } else {
                        children.push(item.clone());
                    }
                }
                node.body = Body::Block(children);
            }
            word::POPULATION if node.head.contains('[') => {
                let text = node.head[word::POPULATION.len()..].trim();
                let (list, suffix) = text
                    .split_once(']')
                    .ok_or_else(|| at(&node, "INVALID_NAME", "expected a population list"))?;
                let children = Section::body(&node)?;
                for id in names(&node, &text[..=list.len()])? {
                    charge(&mut budget, &node, children)?;
                    output.push(block(
                        &node,
                        format!("{} {id}{suffix}", word::POPULATION),
                        children.to_vec(),
                    ));
                }
                continue;
            }
            word::CONDITION => {
                node.body = Body::Block(settings(Section::body(&node)?, false, &mut budget)?);
            }
            word::FACTOR => {
                let id = named(&node)?.to_owned();
                if factors.contains_key(&id) {
                    return Err(at(&node, "DUPLICATE_FACTOR", "factor declared twice"));
                }
                factors.insert(id, node);
                continue;
            }
            word::EXPERIMENT if node.head == word::EXPERIMENT => {
                if let Body::Block(items) = &mut node.body {
                    for item in items.iter().filter(|n| n.head == word::COMBINE) {
                        if combine.replace(item.clone()).is_some() {
                            return Err(at(item, "DUPLICATE_PROPERTY", "Combine appears twice"));
                        }
                    }
                    items.retain(|n| n.head != word::COMBINE);
                }
            }
            _ => {}
        }
        output.push(node);
    }
    if let Some(product) = &combine {
        product_conditions(&mut output, product, &mut factors, &mut budget)?;
    }
    if let Some(unused) = factors.values().min_by_key(|n| n.span.start) {
        return Err(at(
            unused,
            "UNUSED_FACTOR",
            "include this factor in EXPERIMENT Combine",
        ));
    }
    expand_region_groups(&mut output, &mut budget)?;
    Ok((output, combine.is_some()))
}

/// Resolve shared region lists once, then use the existing supply-list lowering.
fn expand_region_groups(nodes: &mut [Node], budget: &mut usize) -> Result<(), Diagnostic> {
    let Some(environment) = nodes.iter_mut().find(|node| node.head == word::ENVIRONMENT) else {
        return Ok(());
    };
    let Body::Block(items) = &mut environment.body else {
        return Ok(());
    };
    if !items.iter().any(|item| keyword(item) == word::REGION_GROUP) {
        return Ok(());
    }
    let mut regions = std::collections::HashSet::new();
    let mut seen = super::DeclarationSpans::new();
    for item in items.iter() {
        match keyword(item) {
            word::REGION => {
                let (id, _) = super::region_header(item)?;
                unique(item, &mut seen, id)?;
                regions.insert(id);
            }
            word::FIELD => unique(item, &mut seen, named(item)?)?,
            _ => {}
        }
    }
    let mut groups = HashMap::new();
    for item in items
        .iter()
        .filter(|item| keyword(item) == word::REGION_GROUP)
    {
        let id = named(item)?;
        unique(item, &mut seen, id)?;
        let (text, _) = value(item)?;
        let members = list(item, text)?;
        let mut used = super::DeclarationSpans::new();
        for &member in &members {
            unique(item, &mut used, member)?;
            if !regions.contains(member) {
                return Err(at(
                    item,
                    "UNKNOWN_REFERENCE",
                    format!("unknown region {member} in group {id}"),
                ));
            }
        }
        groups.insert(
            id.to_owned(),
            members.into_iter().map(str::to_owned).collect::<Vec<_>>(),
        );
    }
    items.retain(|item| keyword(item) != word::REGION_GROUP);
    for condition in nodes
        .iter_mut()
        .filter(|node| keyword(node) == word::CONDITION)
    {
        let Body::Block(settings) = &mut condition.body else {
            continue;
        };
        for supply in settings
            .iter_mut()
            .filter(|node| keyword(node) == word::FOR)
        {
            let Body::Block(entries) = &mut supply.body else {
                continue;
            };
            for entry in entries.iter_mut().filter(|node| keyword(node) == word::IN) {
                let text = entry.head[word::IN.len()..].trim();
                if let Some(members) = groups.get(text) {
                    for _ in members {
                        charge(budget, entry, &[])?;
                    }
                    entry.head = format!("{} [{}]", word::IN, members.join(", "));
                }
            }
        }
    }
    Ok(())
}

fn product_conditions(
    nodes: &mut Vec<Node>,
    product: &Node,
    factors: &mut HashMap<String, Node>,
    budget: &mut usize,
) -> Result<(), Diagnostic> {
    let bases: Vec<_> = nodes
        .iter()
        .filter(|n| keyword(n) == word::CONDITION)
        .collect();
    let [base] = bases.as_slice() else {
        return Err(at(
            product,
            "INVALID_BASE",
            "Combine requires exactly one base CONDITION",
        ));
    };
    let (parent, extends) = condition::header(base)?;
    if extends.is_some() {
        return Err(at(
            base,
            "INVALID_BASE",
            "the base condition cannot extend another condition",
        ));
    }
    let mut rows = vec![(String::new(), Vec::new())];
    for key in value(product)?.0.split('*').map(str::trim) {
        let factor = factors.remove(key).ok_or_else(|| {
            at(
                product,
                "INVALID_FACTOR",
                format!("unknown or repeated factor {key}"),
            )
        })?;
        let choices = Section::body(&factor)?;
        if rows.len().saturating_mul(choices.len()) > 1024 {
            return Err(at(
                product,
                "EXPANSION_LIMIT",
                "Combine exceeds 1024 conditions",
            ));
        }
        let mut seen = HashMap::new();
        let mut options = Vec::new();
        for choice in choices {
            let id = name(choice, &choice.head)?;
            unique(choice, &mut seen, id)?;
            options.push((id, settings(Section::body(choice)?, true, budget)?));
        }
        let mut next = Vec::new();
        for (prefix, prior) in rows {
            for (id, overrides) in &options {
                let label = if prefix.is_empty() {
                    id.to_string()
                } else {
                    format!("{prefix}_{id}")
                };
                name(product, &label)?;
                charge(budget, product, &prior)?;
                charge(budget, product, overrides)?;
                let mut items = prior.clone();
                items.extend_from_slice(overrides);
                next.push((label, items));
            }
        }
        rows = next;
    }
    let parent = parent.to_owned();
    for (label, items) in rows {
        nodes.push(block(
            product,
            format!("{} {label} {} {parent}", word::CONDITION, word::EXTENDS),
            items,
        ));
    }
    Ok(())
}
