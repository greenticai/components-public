use component_transform::{OPS, contract, dispatch};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn inventory() -> Value {
    serde_json::from_str(include_str!("fixtures/network_inventory.json")).unwrap()
}

fn run(op: &str, input: Value) -> Value {
    let out = dispatch(op, &input);
    assert_eq!(out["ok"], true, "{op}: {out}");
    out["result"].clone()
}

#[test]
fn jsonpath_reads_and_filters_nested_record_envelopes() {
    let selected = run(
        "jsonpath_query",
        json!({"data":inventory(),"path":"$[?(@.data.status == 'Ready')].data.id"}),
    );
    assert_eq!(selected["matches"], json!(["asset-a", "asset-c"]));
    assert_eq!(selected["count"], 2);
}

#[test]
fn grouping_counts_actual_status_values_and_recalculates_on_dashboard_return() {
    let mut data = inventory();
    let first = run("json_group_by", json!({"data":data,"field":"data.status"}));
    let counts: BTreeMap<_, _> = first["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| (g["key"].as_str().unwrap(), g["count"].as_u64().unwrap()))
        .collect();
    assert_eq!(
        counts,
        BTreeMap::from([("Ready", 2), ("Degraded", 1), ("Maintenance", 1)])
    );
    data.as_array_mut()
        .unwrap()
        .push(json!({"id":"storage-e","data":{"id":"asset-e","status":"New status from source"}}));
    let refreshed = run("json_group_by", json!({"data":data,"field":"data.status"}));
    assert_eq!(refreshed["count"], data.as_array().unwrap().len());
    assert!(
        refreshed["groups"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["key"] == "New status from source")
    );
    let sum: u64 = refreshed["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["count"].as_u64().unwrap())
        .sum();
    assert_eq!(sum, refreshed["count"].as_u64().unwrap());
}

#[test]
fn choice_sets_and_optional_filters_use_live_values() {
    for field in ["data.vendor", "data.equipment"] {
        let choices = run(
            "json_choices",
            json!({"data":inventory(),"value_field":field,"all_label":"All"}),
        );
        let distinct = run("json_distinct", json!({"data":inventory(),"field":field}));
        assert_eq!(
            choices["choices"].as_array().unwrap().len(),
            distinct["count"].as_u64().unwrap() as usize + 1
        );
        for value in distinct["values"].as_array().unwrap() {
            assert!(
                choices["choices"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|c| c["value"] == *value)
            );
        }
    }
    let all = run(
        "json_filter",
        json!({"data":inventory(),"filters":[{"field":"data.vendor","value":"All"},{"field":"data.equipment","value":"All"}]}),
    );
    assert_eq!(all["records"], inventory());
    let subset = run(
        "json_filter",
        json!({"data":inventory(),"filters":[{"field":"data.vendor","value":"Orion"},{"field":"data.equipment","value":"All"}]}),
    );
    assert_eq!(subset["records"].as_array().unwrap().len(), 2);
}

#[test]
fn site_join_uses_canonical_ids_instead_of_storage_record_ids() {
    let sites = json!([
        {"id":"site-west","data":{"id":"unrelated-canonical-id","name":"Wrong storage-id match"}},
        {"id":"storage-site-west","data":{"id":"site-west","name":"West Campus"}},
        {"id":"storage-site-east","data":{"id":"site-east","name":"East Campus"}}
    ]);
    let joined = run(
        "json_join",
        json!({"left":inventory(),"right":sites,"left_key":"data.site_id","right_key":"data.id","join":"left"}),
    );
    let projected = run(
        "json_project",
        json!({"data":joined["records"],"mapping":{"entity_id":"left.data.id","site":"right.data.name"}}),
    );
    assert_eq!(
        projected["records"][0],
        json!({"entity_id":"asset-a","site":"West Campus"})
    );
    assert_eq!(projected["records"][3]["site"], Value::Null);
}

#[test]
fn parse_sort_and_paginate_without_an_llm() {
    let data = json!([{"id":"storage","data":"{\"id\":\"canonical\",\"score\":9}"}]);
    let parsed = run("json_parse", json!({"data":data,"field":"data"}));
    assert_eq!(parsed[0]["data"]["id"], "canonical");
    let sorted = run("json_sort", json!({"data":inventory(),"by":"data.vendor"}));
    let page = run(
        "json_paginate",
        json!({"data":sorted["sorted"],"offset":1,"limit":2}),
    );
    assert_eq!(page["total"], inventory().as_array().unwrap().len());
    assert_eq!(page["records"].as_array().unwrap().len(), 2);
    assert_eq!(page["has_more"], true);
}

#[test]
fn failures_are_distinct_from_valid_empty_results() {
    let empty = run(
        "jsonpath_query",
        json!({"data":inventory(),"path":"$[?(@.data.status == 'not present')]"}),
    );
    assert_eq!(empty, json!({"matches":[],"count":0}));
    for (op, input) in [
        ("jsonpath_query", json!({"data":inventory(),"path":"$["})),
        ("invented_operation", json!({})),
        (
            "json_filter",
            json!({"data":[],"filters":[{"field":"data.status","value":"Ready","operator":"invented"}]}),
        ),
    ] {
        let out = dispatch(op, &input);
        assert_eq!(out["ok"], false);
        assert!(out["error"].is_string());
        assert!(out.get("result").is_none());
    }
}

#[test]
fn every_advertised_operation_executes_and_conforms_to_its_real_schema() {
    let cases: Vec<(String, Value)> =
        serde_json::from_str(include_str!("fixtures/runtime_cases.json")).unwrap();
    assert_eq!(cases.len(), OPS.len());
    for (op, input) in cases {
        let schema = contract::input_schema(&op).unwrap();
        assert!(
            jsonschema::JSONSchema::compile(&schema)
                .unwrap()
                .is_valid(&input),
            "invalid example input for {op}"
        );
        let out = dispatch(&op, &input);
        assert_eq!(out["ok"], true, "{op}: {out}");
        let schema = contract::output_schema(&op).unwrap();
        assert!(
            jsonschema::JSONSchema::compile(&schema)
                .unwrap()
                .is_valid(&out),
            "output schema drift for {op}: {out}"
        );
    }
}
