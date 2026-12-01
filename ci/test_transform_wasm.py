#!/usr/bin/env python3
"""Run the real node@0.6 WASM with the same Wasmtime version as Cloud Run.

Requires cbor2 and Wasmtime >=45. Pass the native export_contract JSON to
check the actual descriptor and all operation outputs against native tests.
"""
import argparse
import ast
import json
from pathlib import Path
import re
import subprocess

import cbor2


def wave(wasmtime, wasm, call):
    result = subprocess.run([wasmtime, "run", "--invoke", call, wasm],
                            capture_output=True, text=True, timeout=45, check=False)
    if result.returncode:
        raise RuntimeError(result.stderr)
    return result.stdout


def invoke(wasmtime, wasm, operation, data):
    context = ('{tenant-id: "default", team-id: none, user-id: none, '
               'env-id: "local", trace-id: "transform-test", correlation-id: "transform-test", '
               'deadline-ms: 0, attempt: 1, idempotency-key: none, i18n-id: "en"}')
    envelope = ('{ctx: ' + context + ', flow-id: "transform-regression", step-id: "operation", '
                'component-id: "transform", attempt: 1, payload-cbor: ' +
                str(list(cbor2.dumps(data))) + ', metadata-cbor: none}')
    output = wave(wasmtime, wasm, f'invoke({json.dumps(operation)}, {envelope})')
    match = re.search(r'output-cbor: (\[[\d,\s]*\])', output)
    if not match:
        raise RuntimeError(f"node invocation did not return output-cbor: {output}")
    return cbor2.loads(bytes(ast.literal_eval(match.group(1))))


def descriptor(wasmtime, wasm):
    output = wave(wasmtime, wasm, "describe()")
    pattern = (r'\{name: "([^"]+)", summary: (?:none|some\("(?:[^"\\]|\\.)*"\)), '
               r'input: \{schema: inline-cbor\((\[[\d,\s]*\])\).*?'
               r'output: \{schema: inline-cbor\((\[[\d,\s]*\])\)')
    version = re.search(r'^\{name: "[^"]+", version: "([^"]+)"', output).group(1)
    return version, {name: {"input_schema": cbor2.loads(bytes(ast.literal_eval(inputs))),
                   "output_schema": cbor2.loads(bytes(ast.literal_eval(outputs)))}
            for name, inputs, outputs in re.findall(pattern, output, flags=re.S)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--wasmtime", required=True)
    parser.add_argument("--wasm", required=True)
    parser.add_argument("--contract")
    parser.add_argument("--expect-unsupported-jsonpath", action="store_true")
    args = parser.parse_args()
    version, actual = descriptor(args.wasmtime, args.wasm)
    if args.expect_unsupported_jsonpath:
        assert "jsonpath_query" not in actual, actual.keys()
        result = invoke(args.wasmtime, args.wasm, "jsonpath_query", {"data": [], "path": "$[*]"})
        assert result.get("ok") is False and "unsupported op" in str(result.get("error")), result
        print("PASS: exact deployed component reproduces unsupported jsonpath_query")
        return
    expected = json.loads(Path(args.contract).read_text())
    assert version == expected["version"], (version, expected["version"])
    declared = {operation["name"]: operation for operation in expected["operations"]}
    assert set(actual) == set(declared), (actual.keys(), declared.keys())
    for name, schemas in actual.items():
        for field, schema in schemas.items():
            assert schema == declared[name][field], f"WASM/native descriptor drift: {name}.{field}"
    for case in expected["cases"]:
        result = invoke(args.wasmtime, args.wasm, case["operation"], case["input"])
        assert result == case["expected"], (case["operation"], result, case["expected"])
    # Exercise chained business data on the real WASM, beyond isolated ABI cases.
    inventory = json.loads((Path(__file__).resolve().parents[1] /
        "crates/component-transform/tests/fixtures/network_inventory.json").read_text())
    def run(op, data):
        result = invoke(args.wasmtime, args.wasm, op, data)
        assert result.get("ok") is True, (op, result)
        return result["result"]
    grouped = run("json_group_by", {"data": inventory, "field": "data.status"})
    expected_groups = {}
    for row in inventory:
        status = row["data"]["status"]
        expected_groups[status] = expected_groups.get(status, 0) + 1
    assert {g["key"]: g["count"] for g in grouped["groups"]} == expected_groups
    for field in ["vendor", "equipment"]:
        choices = run("json_choices", {"data": inventory, "value_field": "data." + field,
                                       "all_label": "All"})
        assert {c["value"] for c in choices["choices"]} == {
            "All", *(r["data"][field] for r in inventory)}
    filtered = run("json_filter", {"data": inventory, "filters": [
        {"field": "data.vendor", "value": "All"},
        {"field": "data.equipment", "value": "All"}]})
    assert filtered["records"] == inventory
    refreshed = inventory + [{"id": "new-storage-id", "data": {
        "id": "new-entity-id", "status": "Previously unseen source status"}}]
    regrouped = run("json_group_by", {"data": refreshed, "field": "data.status"})
    assert sum(g["count"] for g in regrouped["groups"]) == len(refreshed)
    assert any(g["key"] == "Previously unseen source status" for g in regrouped["groups"])
    sites = [{"id": "site-one", "data": {"id": "wrong-entity", "name": "Wrong site"}},
             {"id": "storage-site-one", "data": {"id": "site-one", "name": "Correct site"}}]
    joined = run("json_join", {"left": [{"id": "storage-asset", "data": {"site_id": "site-one"}}],
        "right": sites, "left_key": "data.site_id", "right_key": "data.id"})
    assert joined["records"][0]["right"]["data"]["name"] == "Correct site"
    failure = invoke(args.wasmtime, args.wasm, "invented_operation", {})
    assert failure.get("ok") is False and "result" not in failure, failure
    invalid = invoke(args.wasmtime, args.wasm, "jsonpath_query", {"data": [], "path": "$["})
    assert invalid.get("ok") is False and "result" not in invalid, invalid
    empty = invoke(args.wasmtime, args.wasm, "jsonpath_query", {"data": [], "path": "$[*]"})
    assert empty == {"ok": True, "result": {"matches": [], "count": 0}}, empty
    print(f"PASS: {len(declared)} real-WASM operations, exact schemas and native outputs; errors differ from empty results")


if __name__ == "__main__":
    main()
