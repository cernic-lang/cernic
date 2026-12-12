#!/usr/bin/env bash
set -euo pipefail
cargo build --locked
compiler="$PWD/target/$CI_RUST_TARGET/debug/cernic"
version=$("$compiler" --version)
echo "$version"
test "$version" = 'cernic 0.3.0'
output=$(mktemp -d)
trap 'rm -rf "$output"' EXIT
for example in hello maximum; do
  "$compiler" build "examples/$example.cernic" -o "$output/$example"
  status=0
  "$output/$example" || status=$?
  echo "$example exit status: $status"
  test "$status" -eq 42
done
