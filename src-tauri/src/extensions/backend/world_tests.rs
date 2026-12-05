use std::fs;
use std::path::Path;

#[test]
fn the_world_file_is_the_contract_byte_for_byte() {
    let contract = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../specs/110-wasm-extension-backend/contracts/backend-world.wit");
    let contract = fs::read(&contract).expect("the contract file exists");
    let copy =
        fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/extensions/backend/world.wit"))
            .expect("the copy exists");
    assert_eq!(contract, copy, "backend/world.wit must equal the contract");
}

#[test]
fn the_world_names_what_the_runtime_links() {
    let wit = include_str!("world.wit");
    assert!(wit.contains("package haex:backend@0.1.0;"));
    assert!(wit.contains("call: func(method: string, params: string) -> result<string, string>;"));
    assert!(wit.contains("export handle: func(invocation: string) -> result<string, string>;"));
    assert_eq!(
        super::runtime::HOST_INTERFACE,
        "haex:backend/host@0.1.0",
        "the linked interface is `host` of the package above"
    );
}
