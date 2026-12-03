#!/usr/bin/env sh
set -eu

# Locate the installed rmb binary from trusted user locations only (never ./target of an audited repo).
find_rmb() {
  if command -v rmb >/dev/null 2>&1; then
    command -v rmb
    return 0
  fi
  if [ -x "${HOME}/.cargo/bin/rmb" ]; then
    printf '%s\n' "${HOME}/.cargo/bin/rmb"
    return 0
  fi
  return 1
}

if RMB_BIN="$(find_rmb)"; then
  exec "$RMB_BIN" "$@"
fi

echo "rmb is not installed or not on PATH." >&2
echo "Install it with: cargo install banger-readme" >&2
exit 127
