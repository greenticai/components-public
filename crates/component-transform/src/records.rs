//! Deterministic collection operations. Field paths are explicit: a storage
//! record's `id` is never substituted for its canonical entity's `data.id`.
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, String>;

pub fn field<'a>(row: &'a Value, path: &str) -> Option<&'a Value> {
    if path.starts_with('/') {
        return row.pointer(path);
    }
    let path = path.strip_prefix("$.").unwrap_or(path);
    if path == "$" || path.is_empty() {
        return Some(row);
    }
    path.split('.').try_fold(row, |value, key| match value {
        Value::Array(items) => key.parse::<usize>().ok().and_then(|i| items.get(i)),
        _ => value.get(key),
    })
}

fn rows<'a>(input: &'a Value, name: &str) -> Result<&'a Vec<Value>> {
    input
        .get(name)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("`{name}` must be an array"))
}

fn path<'a>(input: &'a Value, name: &str) -> Result<&'a str> {
    input
        .get(name)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("`{name}` must be a non-empty field path"))
}

pub fn dispatch(op: &str, input: &Value) -> Option<Result<Value>> {
    Some(match op {
        "json_count" => rows(input, "data").map(|r| json!({"count":r.len()})),
        "json_group_by" => group(input),
        "json_distinct" => distinct(input),
        "json_filter" => filter(input),
        "json_project" => project(input),
        "json_join" => join(input),
        "json_paginate" => paginate(input),
        "json_parse" => parse(input),
        "json_choices" => choices(input),
        _ => return None,
    })
}

fn group(input: &Value) -> Result<Value> {
    let data = rows(input, "data")?;
    let key = path(input, "field")?;
    let mut groups: BTreeMap<String, (Value, Vec<Value>)> = BTreeMap::new();
    for row in data {
        let value = field(row, key).unwrap_or(&Value::Null);
        groups
            .entry(value.to_string())
            .or_insert_with(|| (value.clone(), vec![]))
            .1
            .push(row.clone());
    }
    let groups: Vec<_> = groups
        .into_values()
        .map(|(key, records)| json!({"key":key,"count":records.len(),"records":records}))
        .collect();
    Ok(json!({"groups":groups,"count":data.len()}))
}

fn distinct(input: &Value) -> Result<Value> {
    let data = rows(input, "data")?;
    let key = input
        .get("field")
        .map(|_| path(input, "field"))
        .transpose()?;
    let mut seen = BTreeSet::new();
    let values: Vec<_> = data
        .iter()
        .filter_map(|row| key.map_or(Some(row), |key| field(row, key)))
        .filter(|v| seen.insert(v.to_string()))
        .cloned()
        .collect();
    Ok(json!({"count":values.len(),"values":values}))
}

fn filter(input: &Value) -> Result<Value> {
    let data = rows(input, "data")?;
    let filters = rows(input, "filters")?;
    for f in filters {
        path(f, "field")?;
        if !matches!(
            f.get("operator").and_then(Value::as_str).unwrap_or("eq"),
            "eq" | "ne" | "in" | "contains" | "exists"
        ) {
            return Err("unsupported filter operator".into());
        }
        if f.get("value").is_none() {
            return Err("filter requires `value`".into());
        }
        if f.get("operator").and_then(Value::as_str) == Some("exists") && !f["value"].is_boolean() {
            return Err("the `exists` filter requires a boolean value".into());
        }
        if f.get("ignore_values").is_some_and(|v| !v.is_array()) {
            return Err("ignore_values must be an array".into());
        }
        if f.get("operator").and_then(Value::as_str) == Some("in") && !f["value"].is_array() {
            return Err("the `in` filter requires an array value".into());
        }
    }
    let default_ignored = json!(["All", ""]);
    let records: Vec<_> = data
        .iter()
        .filter(|row| {
            filters.iter().all(|f| {
                let wanted = &f["value"];
                let ignored = f.get("ignore_values").unwrap_or(&default_ignored);
                if ignored
                    .as_array()
                    .is_some_and(|values| values.contains(wanted))
                {
                    return true;
                }
                let value = field(row, f["field"].as_str().unwrap_or_default());
                match f.get("operator").and_then(Value::as_str).unwrap_or("eq") {
                    "eq" => value == Some(wanted),
                    "ne" => value != Some(wanted),
                    "exists" => {
                        value.is_some_and(|v| !v.is_null()) == wanted.as_bool().unwrap_or(true)
                    }
                    "in" => value.is_some_and(|v| {
                        wanted.as_array().is_some_and(|values| values.contains(v))
                    }),
                    "contains" => value.is_some_and(|v| match v {
                        Value::Array(items) => items.contains(wanted),
                        Value::String(text) => wanted.as_str().is_some_and(|s| text.contains(s)),
                        _ => false,
                    }),
                    _ => false,
                }
            })
        })
        .cloned()
        .collect();
    Ok(json!({"count":records.len(),"records":records}))
}

fn project(input: &Value) -> Result<Value> {
    let data = rows(input, "data")?;
    let mapping = input
        .get("mapping")
        .and_then(Value::as_object)
        .ok_or("mapping must be an object of field paths")?;
    if mapping
        .values()
        .any(|v| v.as_str().is_none_or(str::is_empty))
    {
        return Err("mapping values must be non-empty field paths".into());
    }
    let records: Vec<_> = data
        .iter()
        .map(|row| {
            Value::Object(
                mapping
                    .iter()
                    .map(|(name, source)| {
                        (
                            name.clone(),
                            field(row, source.as_str().unwrap_or_default())
                                .cloned()
                                .unwrap_or(Value::Null),
                        )
                    })
                    .collect(),
            )
        })
        .collect();
    Ok(json!({"count":records.len(),"records":records}))
}

fn join(input: &Value) -> Result<Value> {
    let left = rows(input, "left")?;
    let right = rows(input, "right")?;
    let left_key = path(input, "left_key")?;
    let right_key = path(input, "right_key")?;
    let mode = input.get("join").and_then(Value::as_str).unwrap_or("left");
    if !matches!(mode, "left" | "inner") {
        return Err("join must be left or inner".into());
    }
    let mut index: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for row in right {
        if let Some(key) = field(row, right_key).filter(|v| !v.is_null()) {
            index.entry(key.to_string()).or_default().push(row);
        }
    }
    let mut records = vec![];
    for row in left {
        let matches = field(row, left_key)
            .filter(|v| !v.is_null())
            .and_then(|v| index.get(&v.to_string()));
        if let Some(matches) = matches {
            for matched in matches {
                records.push(json!({"left":row,"right":matched}));
            }
        } else if mode == "left" {
            records.push(json!({"left":row,"right":null}));
        }
    }
    Ok(json!({"count":records.len(),"records":records}))
}

fn paginate(input: &Value) -> Result<Value> {
    let data = rows(input, "data")?;
    let number = |name: &str, default: usize| -> Result<usize> {
        input.get(name).map_or(Ok(default), |v| {
            v.as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| format!("{name} must be a non-negative integer"))
        })
    };
    let offset = number("offset", 0)?;
    let limit = number("limit", 50)?;
    let records: Vec<_> = data.iter().skip(offset).take(limit).cloned().collect();
    Ok(
        json!({"count":records.len(),"total":data.len(),"offset":offset,"has_more":offset.saturating_add(records.len())<data.len(),"records":records}),
    )
}

fn parse(input: &Value) -> Result<Value> {
    let mut data = input.get("data").cloned().ok_or("missing data")?;
    fn parse_value(v: &mut Value) -> Result<()> {
        let text = v
            .as_str()
            .ok_or("json_parse requires a JSON-encoded string")?;
        *v = serde_json::from_str(text).map_err(|_| "invalid JSON-encoded string".to_string())?;
        Ok(())
    }
    fn apply(row: &mut Value, path: &str) -> Result<()> {
        if path == "$" {
            return parse_value(row);
        }
        let pointer = if path.starts_with('/') {
            path.to_string()
        } else {
            format!(
                "/{}",
                path.strip_prefix("$.")
                    .unwrap_or(path)
                    .split('.')
                    .map(|p| p.replace('~', "~0").replace('/', "~1"))
                    .collect::<Vec<_>>()
                    .join("/")
            )
        };
        parse_value(
            row.pointer_mut(&pointer)
                .ok_or_else(|| format!("field {path} is missing"))?,
        )
    }
    if input.get("field").is_some() {
        let key = path(input, "field")?;
        if let Value::Array(records) = &mut data {
            for row in records {
                apply(row, key)?;
            }
        } else {
            apply(&mut data, key)?;
        }
    } else {
        parse_value(&mut data)?;
    }
    Ok(data)
}

fn choices(input: &Value) -> Result<Value> {
    let data = rows(input, "data")?;
    let value_path = input
        .get("value_field")
        .map(|_| path(input, "value_field"))
        .transpose()?;
    let title_path = input
        .get("title_field")
        .map(|_| path(input, "title_field"))
        .transpose()?;
    let scalar = |v: &Value| -> Result<String> {
        match v {
            Value::String(s) => Ok(s.clone()),
            Value::Number(_) | Value::Bool(_) => Ok(v.to_string()),
            _ => Err("choice titles and values must be strings, numbers or booleans".into()),
        }
    };
    let mut seen = BTreeSet::new();
    let mut choices = vec![];
    for row in data {
        let Some(value) = value_path
            .map_or(Some(row), |p| field(row, p))
            .filter(|v| !v.is_null())
        else {
            continue;
        };
        let value = scalar(value)?;
        if !seen.insert(value.clone()) {
            continue;
        }
        let title = title_path
            .and_then(|p| field(row, p))
            .map(&scalar)
            .transpose()?
            .unwrap_or_else(|| value.clone());
        choices.push(json!({"title":title,"value":value}));
    }
    choices.sort_by(|a, b| a["title"].as_str().cmp(&b["title"].as_str()));
    if let Some(label) = input.get("all_label").and_then(Value::as_str) {
        let value = input
            .get("all_value")
            .and_then(Value::as_str)
            .unwrap_or("All");
        choices.insert(0, json!({"title":label,"value":value}));
    }
    Ok(json!({"count":choices.len(),"choices":choices}))
}
