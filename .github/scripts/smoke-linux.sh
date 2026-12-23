#!/usr/bin/env bash
set -euo pipefail
cargo build --locked
compiler="$PWD/target/$CI_RUST_TARGET/debug/cernic"
version=$("$compiler" --version)
echo "$version"
test "$version" = 'cernic 0.23.0'
output=$(mktemp -d)
trap 'rm -rf "$output"' EXIT
for example in hello maximum factorial gcd initialization ownership destruction cleanup borrowing reborrowing borrowed_returns returned_reborrows field_borrowing projected_returns nested_aggregates nested_borrowing fixed_arrays indexed_borrowing structural_copy copy_borrowing constant_arrays constant_projections named_constants aggregate_constants aggregate_defaults immutable_statics runtime_indexing integer_conversions bitwise_shifts nominal_enums payload_enums advanced_matching; do
  expected=42
  case "$example" in factorial) expected=120 ;; gcd) expected=21 ;; esac
  "$compiler" build "examples/$example.cernic" -o "$output/$example"
  status=0
  "$output/$example" || status=$?
  echo "$example exit status: $status"
  test "$status" -eq "$expected"
done
