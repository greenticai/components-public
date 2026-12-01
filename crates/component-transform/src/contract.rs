//! Executable operation names and JSON schemas used by node.describe().
use serde_json::{Value, json};

pub const OPS: &[&str] = &[
    "json_validate",
    "jsonpath_query",
    "json_merge_patch",
    "json_reshape",
    "json_flatten",
    "json_unflatten",
    "json_dedup",
    "json_pick",
    "json_omit",
    "json_patch",
    "json_diff",
    "json_sort",
    "json_count",
    "json_filter",
    "json_group_by",
    "json_distinct",
    "json_project",
    "json_join",
    "json_paginate",
    "json_parse",
    "json_choices",
];

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}
fn array(items: Value) -> Value {
    json!({"type":"array","items":items})
}
fn text() -> Value {
    json!({"type":"string","minLength":1})
}
fn count() -> Value {
    json!({"type":"integer","minimum":0})
}
fn field() -> Value {
    json!({"type":"string","minLength":1,"description":"Exact dotted or JSON Pointer field path; use data.id for a canonical identifier inside a record envelope, not the storage record id."})
}

pub fn input_schema(op: &str) -> Option<Value> {
    Some(match op {
        "json_validate" => object(
            json!({"data":{},"schema":{"type":"object"}}),
            &["data", "schema"],
        ),
        "jsonpath_query" => object(json!({"data":{},"path":text()}), &["data", "path"]),
        "json_merge_patch" => object(json!({"target":{},"patch":{}}), &["target", "patch"]),
        "json_reshape" => object(
            json!({"data":{},"mapping":{"type":"object","additionalProperties":text()}}),
            &["data", "mapping"],
        ),
        "json_flatten" | "json_unflatten" => object(
            json!({"data":if op=="json_unflatten" {json!({"type":"object"})} else {json!({})},"separator":text(),"delimiter":text()}),
            &["data"],
        ),
        "json_dedup" | "json_count" => object(json!({"data":array(json!({}))}), &["data"]),
        "json_pick" | "json_omit" => object(
            json!({"data":{"type":"object"},"keys":array(text())}),
            &["data", "keys"],
        ),
        "json_patch" => object(
            json!({"data":{},"patch":array(json!({"type":"object"}))}),
            &["data", "patch"],
        ),
        "json_diff" => object(json!({"from":{},"to":{}}), &["from", "to"]),
        "json_sort" => object(
            json!({"data":array(json!({})),"by":field(),"descending":{"type":"boolean","default":false}}),
            &["data"],
        ),
        "json_filter" => {
            let filter = object(
                json!({"field":field(),"operator":{"type":"string","enum":["eq","ne","in","contains","exists"],"default":"eq"},"value":{},"ignore_values":{"type":"array","default":["All",""]}}),
                &["field", "value"],
            );
            object(
                json!({"data":array(json!({})),"filters":array(filter)}),
                &["data", "filters"],
            )
        }
        "json_group_by" => object(
            json!({"data":array(json!({})),"field":field()}),
            &["data", "field"],
        ),
        "json_distinct" => object(json!({"data":array(json!({})),"field":field()}), &["data"]),
        "json_project" => object(
            json!({"data":array(json!({})),"mapping":{"type":"object","additionalProperties":field()}}),
            &["data", "mapping"],
        ),
        "json_join" => object(
            json!({"left":array(json!({})),"right":array(json!({})),"left_key":field(),"right_key":field(),"join":{"type":"string","enum":["left","inner"],"default":"left"}}),
            &["left", "right", "left_key", "right_key"],
        ),
        "json_paginate" => object(
            json!({"data":array(json!({})),"offset":count(),"limit":count()}),
            &["data"],
        ),
        "json_parse" => object(
            json!({"data":{"type":["string","object","array"]},"field":field()}),
            &["data"],
        ),
        "json_choices" => object(
            json!({"data":array(json!({})),"value_field":field(),"title_field":field(),"all_label":{"type":"string"},"all_value":{"type":"string","default":"All"}}),
            &["data"],
        ),
        _ => return None,
    })
}

pub fn output_schema(op: &str) -> Option<Value> {
    let result = match op {
        "json_validate" => object(
            json!({"valid":{"type":"boolean"},"errors":array(json!({"type":"string"}))}),
            &["valid", "errors"],
        ),
        "jsonpath_query" => object(
            json!({"matches":array(json!({})),"count":count()}),
            &["matches", "count"],
        ),
        "json_dedup" => object(
            json!({"result":array(json!({})),"removed":count()}),
            &["result", "removed"],
        ),
        "json_count" => object(json!({"count":count()}), &["count"]),
        "json_diff" => object(
            json!({"patch":array(json!({"type":"object"})),"changed":{"type":"boolean"}}),
            &["patch", "changed"],
        ),
        "json_sort" => object(
            json!({"sorted":array(json!({})),"count":count()}),
            &["sorted", "count"],
        ),
        "json_group_by" => object(
            json!({"groups":array(object(json!({"key":{},"count":count(),"records":array(json!({}))}), &["key","count","records"])),"count":count()}),
            &["groups", "count"],
        ),
        "json_distinct" => object(
            json!({"values":array(json!({})),"count":count()}),
            &["values", "count"],
        ),
        "json_filter" | "json_project" | "json_join" => object(
            json!({"records":array(json!({})),"count":count()}),
            &["records", "count"],
        ),
        "json_paginate" => object(
            json!({"records":array(json!({})),"count":count(),"total":count(),"offset":count(),"has_more":{"type":"boolean"}}),
            &["records", "count", "total", "offset", "has_more"],
        ),
        "json_choices" => object(
            json!({"choices":array(object(json!({"title":{"type":"string"},"value":{"type":"string"}}), &["title","value"])),"count":count()}),
            &["choices", "count"],
        ),
        op if OPS.contains(&op) => json!({}),
        _ => return None,
    };
    Some(
        json!({"type":"object","required":["ok"],"properties":{"ok":{"type":"boolean"},"result":result,"error":{"type":"string"}},"additionalProperties":false,"oneOf":[
            object(json!({"ok":{"const":true},"result":result}), &["ok","result"]),
            object(json!({"ok":{"const":false},"error":{"type":"string"}}), &["ok","error"])
        ]}),
    )
}

pub fn catalog() -> Value {
    json!({"component":"transform","version":env!("CARGO_PKG_VERSION"),"operations":OPS.iter().map(|op| json!({
        "name":op,"input_schema":input_schema(op),"output_schema":output_schema(op)
    })).collect::<Vec<_>>()})
}
