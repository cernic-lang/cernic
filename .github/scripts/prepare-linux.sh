#!/usr/bin/env bash
set -euo pipefail
cat /etc/os-release
uname -m
test "$(uname -m)" = x86_64
components=()
if [[ "$CI_RUST_VERSION" == 1.99.1 ]]; then
  components=(--component rustfmt --component clippy)
fi
rustup toolchain install "$RUSTUP_TOOLCHAIN" --profile minimal --no-self-update "${components[@]}"
rustc -vV
cargo --version
rustup show active-toolchain
test "$(rustc -vV | sed -n 's/^host: //p')" = "$CI_RUST_TARGET"
test "$(rustc -vV | sed -n 's/^release: //p')" = "$CI_RUST_VERSION"
command -v cc
cc --version
test -x /bin/kill
# A real link/run checks the startup objects and runtime libraries together.
probe=$(mktemp -d)
trap 'rm -rf "$probe"' EXIT
printf 'int main(void) { return 0; }\n' > "$probe/probe.c"
cc "$probe/probe.c" -o "$probe/probe"
"$probe/probe"
