//! Zero-dependency Clash/Mihomo YAML section & flow-map lexer/parser helpers.

use crate::VecMap;
use std::collections::BTreeMap;

use crate::config::ConfigError;

/// Maximum permitted nesting depth for inline YAML flow maps (`{a:{b:{...}}}`) to prevent stack overflow DoS.
pub(crate) const MAX_INLINE_YAML_DEPTH: usize = 16;

pub(crate) type NamedYamlMap = (String, BTreeMap<String, String>);

pub(crate) fn split_top_level_sections(text: &str) -> VecMap<String, Vec<String>> {
    let mut sections: VecMap<String, Vec<String>> = VecMap::new();
    let mut current_sec: Option<String> = None;
    for line in text.lines() {
        let stripped = strip_yaml_comment(line).trim_end();
        let trimmed = stripped.trim();
        if trimmed.is_empty() {
            continue;
        }
        let indent = stripped
            .bytes()
            .take_while(|&b| b == b' ' || b == b'\t')
            .count();
        if indent == 0 && !trimmed.starts_with('-') {
            if let Some((k, rest)) = trimmed.split_once(':') {
                let sec_name = clean_yaml_scalar(k).to_ascii_lowercase();
                current_sec = Some(sec_name.clone());
                let r = rest.trim();
                if !r.is_empty() && r != "[]" && r != "{}" {
                    sections.entry(sec_name).or_default().push(r.to_string());
                }
            } else {
                current_sec = None;
            }
            continue;
        }
        if let Some(ref sec) = current_sec {
            sections
                .entry(sec.clone())
                .or_default()
                .push(stripped.to_string());
        }
    }
    sections
}

pub(crate) fn parse_yaml_map_list(
    lines: &[String],
    max_items: usize,
) -> Result<Vec<BTreeMap<String, String>>, ConfigError> {
    let mut dash_indent: Option<usize> = None;
    let mut current: Option<BTreeMap<String, String>> = None;
    let mut scope_stack: Vec<(usize, String)> = Vec::new();
    let mut last_key: Option<String> = None;
    let mut raw_maps: Vec<BTreeMap<String, String>> = Vec::new();

    for line in lines {
        let trimmed = line.trim();
        let indent = line
            .bytes()
            .take_while(|&b| b == b' ' || b == b'\t')
            .count();

        if let Some(after_dash) = trimmed.strip_prefix('-') {
            let is_nested_list_item = dash_indent.is_some_and(|base| indent > base)
                && current.is_some()
                && last_key.is_some();
            if is_nested_list_item {
                let item = clean_yaml_scalar(after_dash.trim());
                if !item.is_empty()
                    && let (Some(map), Some(k)) = (current.as_mut(), last_key.as_ref())
                {
                    let entry = map.entry(k.clone()).or_default();
                    if !entry.is_empty() {
                        entry.push(',');
                    }
                    entry.push_str(&item);
                }
                continue;
            }
            if dash_indent.is_none() {
                dash_indent = Some(indent);
            }
            if let Some(map) = current.take() {
                push_bounded(&mut raw_maps, map, max_items, "Clash YAML list")?;
            }
            scope_stack.clear();
            last_key = None;
            let body = after_dash.trim();
            if body.starts_with('{') && body.ends_with('}') {
                let inline = parse_inline_yaml_map(&body[1..body.len() - 1], 1)?;
                push_bounded(&mut raw_maps, inline, max_items, "Clash YAML list")?;
            } else {
                let mut map = BTreeMap::new();
                if let Some((k, raw_v)) = split_yaml_kv_raw(body) {
                    insert_kv_or_nested(&mut map, None, &k, raw_v, &mut last_key, 0)?;
                }
                current = Some(map);
            }
        } else if let Some(ref mut map) = current
            && let Some((k, raw_v)) = split_yaml_kv_raw(trimmed)
        {
            while scope_stack.last().is_some_and(|(ind, _)| indent <= *ind) {
                scope_stack.pop();
            }
            let prefix = join_scope(&scope_stack);
            if raw_v.is_empty() {
                scope_stack.push((indent, k.clone()));
                last_key = Some(match prefix {
                    Some(p) => format!("{p}.{k}"),
                    None => k,
                });
            } else {
                insert_kv_or_nested(map, prefix.as_deref(), &k, raw_v, &mut last_key, 0)?;
            }
        }
    }
    if let Some(map) = current.take() {
        push_bounded(&mut raw_maps, map, max_items, "Clash YAML list")?;
    }
    Ok(raw_maps)
}

pub(crate) fn parse_yaml_named_maps(
    lines: &[String],
    max_items: usize,
) -> Result<Vec<NamedYamlMap>, ConfigError> {
    let mut base_indent: Option<usize> = None;
    let mut current_name: Option<String> = None;
    let mut current_map: BTreeMap<String, String> = BTreeMap::new();
    let mut scope_stack: Vec<(usize, String)> = Vec::new();
    let mut last_key: Option<String> = None;
    let mut out = Vec::new();

    for line in lines {
        let trimmed = line.trim();
        let indent = line
            .bytes()
            .take_while(|&b| b == b' ' || b == b'\t')
            .count();
        if base_indent.is_none() {
            base_indent = Some(indent);
        }
        let Some((k, raw_v)) = split_yaml_kv_raw(trimmed) else {
            continue;
        };
        if base_indent == Some(indent) {
            if let Some(prev_name) = current_name.take() {
                push_bounded(
                    &mut out,
                    (prev_name, std::mem::take(&mut current_map)),
                    max_items,
                    "Clash YAML named map section",
                )?;
            }
            scope_stack.clear();
            last_key = None;
            if raw_v.starts_with('{') && raw_v.ends_with('}') {
                let inline = parse_inline_yaml_map(&raw_v[1..raw_v.len() - 1], 1)?;
                push_bounded(
                    &mut out,
                    (k, inline),
                    max_items,
                    "Clash YAML named map section",
                )?;
            } else {
                current_name = Some(k);
            }
        } else if current_name.is_some() {
            while scope_stack.last().is_some_and(|(ind, _)| indent <= *ind) {
                scope_stack.pop();
            }
            let prefix = join_scope(&scope_stack);
            if raw_v.is_empty() {
                scope_stack.push((indent, k.clone()));
                last_key = Some(match prefix {
                    Some(p) => format!("{p}.{k}"),
                    None => k,
                });
            } else {
                insert_kv_or_nested(
                    &mut current_map,
                    prefix.as_deref(),
                    &k,
                    raw_v,
                    &mut last_key,
                    0,
                )?;
            }
        }
    }
    if let Some(prev_name) = current_name.take() {
        push_bounded(
            &mut out,
            (prev_name, current_map),
            max_items,
            "Clash YAML named map section",
        )?;
    }
    Ok(out)
}

fn push_bounded<T>(
    vec: &mut Vec<T>,
    item: T,
    max_items: usize,
    label: &str,
) -> Result<(), ConfigError> {
    if vec.len() >= max_items {
        return Err(ConfigError::ParseError(format!(
            "{label} exceeds maximum {max_items} items"
        )));
    }
    vec.push(item);
    Ok(())
}

fn join_scope(scope_stack: &[(usize, String)]) -> Option<String> {
    if scope_stack.is_empty() {
        None
    } else {
        Some(
            scope_stack
                .iter()
                .map(|(_, s)| s.as_str())
                .collect::<Vec<_>>()
                .join("."),
        )
    }
}

fn insert_kv_or_nested(
    map: &mut BTreeMap<String, String>,
    prefix: Option<&str>,
    key: &str,
    raw_val: &str,
    last_key: &mut Option<String>,
    depth: usize,
) -> Result<(), ConfigError> {
    let full_key = match prefix {
        Some(p) => format!("{p}.{key}"),
        None => key.to_string(),
    };
    *last_key = Some(full_key.clone());
    if raw_val.starts_with('{') && raw_val.ends_with('}') {
        let nested = parse_inline_yaml_map(&raw_val[1..raw_val.len() - 1], depth + 1)?;
        for (nk, nv) in nested {
            map.insert(format!("{full_key}.{nk}"), nv);
        }
        return Ok(());
    }
    let val = parse_yaml_scalar_or_list(raw_val);
    if !val.is_empty() {
        map.insert(full_key, val);
    }
    Ok(())
}

pub(crate) fn strip_yaml_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let mut prev_ws = true;
    for (idx, ch) in line.char_indices() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '#' if !in_single && !in_double && prev_ws => return &line[..idx],
            _ => {}
        }
        prev_ws = ch.is_whitespace();
    }
    line
}

fn parse_inline_yaml_map(
    inner: &str,
    depth: usize,
) -> Result<BTreeMap<String, String>, ConfigError> {
    if depth > MAX_INLINE_YAML_DEPTH {
        return Err(ConfigError::ParseError(format!(
            "inline YAML nesting depth exceeds maximum ({MAX_INLINE_YAML_DEPTH})"
        )));
    }
    let mut map = BTreeMap::new();
    let mut dummy = None;
    for pair in split_top_level_commas(inner) {
        if let Some((k, raw_v)) = split_yaml_kv_raw(pair.trim())
            && !raw_v.is_empty()
        {
            insert_kv_or_nested(&mut map, None, &k, raw_v, &mut dummy, depth)?;
        }
    }
    Ok(map)
}

fn split_top_level_commas(input: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0usize;
    let mut depth = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    for (idx, ch) in input.char_indices() {
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            '[' | '{' if !in_single && !in_double => depth += 1,
            ']' | '}' if !in_single && !in_double => depth = depth.saturating_sub(1),
            ',' if !in_single && !in_double && depth == 0 => {
                parts.push(&input[start..idx]);
                start = idx + 1;
            }
            _ => {}
        }
    }
    parts.push(&input[start..]);
    parts
}

fn split_yaml_kv_raw(input: &str) -> Option<(String, &str)> {
    let (k, v) = input.split_once(':')?;
    let key = clean_yaml_scalar(k);
    if key.is_empty() {
        return None;
    }
    Some((key, v.trim()))
}

fn parse_yaml_scalar_or_list(val_raw: &str) -> String {
    if val_raw.starts_with('[') && val_raw.ends_with(']') {
        let items: Vec<String> = split_top_level_commas(&val_raw[1..val_raw.len() - 1])
            .into_iter()
            .map(clean_yaml_scalar)
            .filter(|s| !s.is_empty())
            .collect();
        items.join(",")
    } else {
        clean_yaml_scalar(val_raw)
    }
}

pub(crate) fn clean_yaml_scalar(s: &str) -> String {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        t[1..t.len() - 1].to_string()
    } else {
        t.to_string()
    }
}
