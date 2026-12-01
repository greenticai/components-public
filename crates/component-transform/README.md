# Transform runtime

Pure deterministic JSON transformations exported through `greentic:component/node@0.6.0`.
`src/contract.rs` is the operation and schema source for `describe()` and the native
`export_contract` example. The dispatcher implements every advertised operation.
JSONPath queries and reshape run in the default build; the historical `jsonpath`
feature flag remains a compatibility alias.

Operations retain the existing `{ "ok": true, "result": ... }` envelope.
An operation failure returns `{ "ok": false, "error": "..." }`; it is never an
empty successful result. Hosts must inspect this application envelope as well as
the outer WIT invocation status, and route failures through `on_error`.

## Record collections

Use explicit field paths for nested envelopes: `data.vendor`, `data.status`,
`data.site_id`. Dotted paths, JSON Pointer paths and `$` for the current value are
supported by collection operations. `jsonpath_query` and `json_reshape` use full
JSONPath expressions instead.

| Operation | Input | Result fields |
| --- | --- | --- |
| `json_count` | `data` array | `count` |
| `json_filter` | `data`, `filters` | `records`, `count` |
| `json_group_by` | `data`, `field` | `groups` with `key`, `count`, `records`; `count` |
| `json_distinct` | `data`, optional `field` | `values`, `count` |
| `json_project` | `data`, `mapping` output-name/path mapping | `records`, `count` |
| `json_join` | `left`, `right`, `left_key`, `right_key`, optional `join` | `records` with `left`/`right`, `count` |
| `json_paginate` | `data`, optional `offset`/`limit` | `records`, `count`, `total`, `offset`, `has_more` |
| `json_parse` | `data`, optional `field` | parsed value or records |
| `json_choices` | `data`, `value_field`, optional `title_field`/`all_label`/`all_value` | Adaptive Card `choices`, `count` |

`json_sort` accepts nested `by` paths. Existing pick, omit, dedup, patch, diff,
merge-patch, validation, flatten and unflatten operations are retained. Flatten
and unflatten accept `separator` and the design-tool compatibility alias
`delimiter` (`separator` takes precedence).

Filters support `eq`, `ne`, `in`, `contains` and `exists`. Optional values `All`
and the empty string skip their filter by default; `ignore_values` customizes
this behavior. Groups and choices derive their values from the actual records.
Missing join keys never match. Choose canonical join keys explicitly: an outer
storage record `id` is independent of an entity's `data.id`. No operation guesses
that those identifiers are interchangeable.

Read and aggregate again when returning to a dashboard. The component is
stateless; it does not cache previous statistics or know any domain's vendors,
statuses or record counts.

## Verification and publication

Run `ci/local_check.sh` for the repository checks. In addition, execute the real
WASM using the same Wasmtime version as the target cloud runtime:

```sh
cargo test -p component-transform --locked
cargo run -p component-transform --example export_contract --locked > transform-contract.json
cargo build -p component-transform --release --target wasm32-wasip2 --locked
python ci/test_transform_wasm.py --wasmtime /path/to/wasmtime-45.0.3 \
  --wasm target/wasm32-wasip2/release/component_transform.wasm \
  --contract transform-contract.json
```

The Python check requires `cbor2==6.3.0`. It compares the WASM's actual descriptor,
version and outputs against native contracts for all operations, exercises nested
record grouping/choices/filtering/canonical joins and checks failures separately
from empty results. The Transform runtime workflow performs this check and can
publish a unique, source-annotated OCI candidate on explicit dispatch. Consumers
must pin its manifest digest and WASM hash; a design extension's own version does
not establish which operations its separately pinned runtime implements.
