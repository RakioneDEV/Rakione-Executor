// SPDX-License-Identifier: AGPL-3.0-or-later
use rakione::core::luau::compiler::compile;

#[test]
fn compiles_to_accepted_version() {
    let blob = compile("print(\"rakione\")").expect("compile failed");
    assert!(blob.len() > 4);
    let v = blob[0];
    assert!((3..=14).contains(&v), "version byte {v} outside game range [3,14]");
    println!("version byte {v}, {} bytes, head: {:02x?}", blob.len(), &blob[..8.min(blob.len())]);
}

#[test]
fn compile_error_returns_err_not_blob() {
    assert!(compile("this is (not valid luau").is_err());
}
