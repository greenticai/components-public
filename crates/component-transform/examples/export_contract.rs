fn main() {
    let cases: Vec<(String, serde_json::Value)> =
        serde_json::from_str(include_str!("../tests/fixtures/runtime_cases.json"))
            .expect("runtime cases");
    let mut catalog = component_transform::contract::catalog();
    catalog["cases"]=serde_json::json!(cases.iter().map(|(op,input)|serde_json::json!({"operation":op,"input":input,"expected":component_transform::dispatch(op,input)})).collect::<Vec<_>>());
    println!(
        "{}",
        serde_json::to_string_pretty(&catalog).expect("serialize contract")
    );
}
