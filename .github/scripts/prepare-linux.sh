#!/usr/bin/env bash
set -euo pipefail
if [[ "${CERNIC_CI_CONTAIN_CORES:-}" == 1 ]]; then
  # Opt-in ONLY for the disposable GitHub-hosted Primary Linux VM. Never apply
  # this kernel-wide setting on developer machines, self-hosted runners or MSRV.
  if [[ "${GITHUB_ACTIONS:-}" != true || "${RUNNER_ENVIRONMENT:-}" != github-hosted ||
        "${RUNNER_OS:-}" != Linux || "${GITHUB_JOB:-}" != primary ||
        "${CI_RUST_TARGET:-}" != x86_64-unknown-linux-gnu || "$(uname -s)" != Linux ]]; then
    echo '::error::Crash containment requires the GitHub-hosted Primary Linux job.' >&2
    exit 1
  fi
  if [[ -n "${BASH_ENV:-}" || -z "${RUNNER_TEMP:-}" || -z "${GITHUB_ENV:-}" ]]; then
    echo '::error::Crash containment requires runner temp/env files and no existing BASH_ENV.' >&2
    exit 1
  fi

  # core(5): RLIMIT_CORE is ignored for piped handlers. Bypass their invocation,
  # rather than stopping a service which the kernel/socket could activate again.
  # https://man7.org/linux/man-pages/man5/core.5.html
  # This is a live sysctl only, not persistent configuration. Keep it through job
  # cleanup; the disposable VM is discarded, so no restoration is appropriate.
  core_env=$(mktemp "$RUNNER_TEMP/cernic-core-env.XXXXXX")
  cat > "$core_env" <<'BASH'
# Sourced by every subsequent noninteractive Bash, including fresh Actions steps.
# Do not print on success: nested shells may be used in command substitutions.
if ! ulimit -S -c 0 || ! ulimit -H -c 0; then
  echo '::error::Unable to set zero core-file limits.' >&2
  exit 1
fi
if [[ "$(cat /proc/sys/kernel/core_pattern)" != core ||
      "$(ulimit -S -c)" != 0 || "$(ulimit -H -c)" != 0 ]]; then
  echo '::error::Crash containment is ineffective: require core_pattern=core and zero core limits.' >&2
  exit 1
fi
BASH
  if ! sudo -n sysctl -w kernel.core_pattern=core; then
    echo '::error::Unable to configure the disposable runner core pattern.' >&2
    exit 1
  fi
  export BASH_ENV="$core_env"
  source "$BASH_ENV"
  # A preparation shell's limits do not propagate to later Actions step shells.
  # Publish the startup file job-locally; Windows and MSRV never opt into it.
  printf 'BASH_ENV=%s\n' "$BASH_ENV" >> "$GITHUB_ENV"
  bash --noprofile --norc -e -o pipefail <<'VERIFY'
python3 - <<'PY'
import pathlib
import resource
assert resource.getrlimit(resource.RLIMIT_CORE) == (0, 0)
assert pathlib.Path('/proc/sys/kernel/core_pattern').read_text().strip() == 'core'
print('Verified child crash containment: core_pattern=core; RLIMIT_CORE soft=0 hard=0')
PY
VERIFY
fi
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
