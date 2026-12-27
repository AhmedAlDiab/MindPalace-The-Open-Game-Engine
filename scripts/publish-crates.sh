#!/usr/bin/env bash
# Topological crates.io packaging, publishing, and version-parity script for
# MindPalace. Never publishes without explicit --publish and CARGO_REGISTRY_TOKEN.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO_ROOT"

# Single source of truth for topological publish order (layers 0 -> 6).
# `mindpalace-render-2d` precedes `mindpalace-render-3d` because
# `mindpalace-render-3d` has a dev-dependency on `mindpalace-render-2d`.
PUBLISH_ORDER=(
  mindpalace-core
  mindpalace-platform
  mindpalace-audio
  mindpalace-schema
  mindpalace-ecs
  mindpalace-physics-2d
  mindpalace-render
  mindpalace-ui
  mindpalace-tools
  mindpalace-render-2d
  mindpalace-render-3d
  mindpalace-runtime
  mindpalace-android
  mindpalace-desktop
  mindpalace-mobile-kit
  mindpalace-script
  mindpalace-player-host
  mindpalace-runner
  mindpalace-web
  mindpalace-cli
)

USER_AGENT="mindpalace-publish-script (https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine)"
MAX_TARBALL_BYTES=$((10 * 1024 * 1024))

MODE=""
STRICT=0
DELAY_SECS=5

usage() {
  cat <<'EOF'
Usage: scripts/publish-crates.sh (--dry-run | --publish | --check-parity) [options]

Modes:
  --dry-run         Package all 20 publishable crates locally, verify tarball
                    size/allowlists, and run workspace publish dry-run when the
                    registry index is reachable.
  --publish         Publish all 20 crates in topological order to crates.io.
                    Requires CARGO_REGISTRY_TOKEN.
  --check-parity    Compare crates.io published versions against Cargo.toml.
                    Skips cleanly pre-first-publish on untagged refs; fails
                    closed on tagged releases or with --strict.

Options:
  --strict          Force fail-closed parity checking even on untagged refs.
  --delay-secs N    Delay between consecutive publishes (default: 5).
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run)
      MODE="dry-run"
      shift
      ;;
    --publish)
      MODE="publish"
      shift
      ;;
    --check-parity)
      MODE="check-parity"
      shift
      ;;
    --strict)
      STRICT=1
      shift
      ;;
    --delay-secs)
      [[ $# -ge 2 ]] || { echo "error: --delay-secs requires a value" >&2; exit 2; }
      DELAY_SECS="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument '$1'" >&2
      usage >&2
      exit 2
      ;;
  esac
done

[[ -n "$MODE" ]] || { usage >&2; exit 2; }

workspace_version() {
  awk '
    /^\[workspace\.package\][[:space:]]*$/ { in_sec = 1; next }
    /^\[/ { in_sec = 0 }
    in_sec && /^version[[:space:]]*=/ {
      sub(/^[^"]*"/, "")
      sub(/".*$/, "")
      print
      exit
    }
  ' Cargo.toml
}

VERSION="$(workspace_version)"
[[ -n "$VERSION" ]] || { echo "error: could not parse [workspace.package].version from Cargo.toml" >&2; exit 1; }

# Print "<http_code> <max_stable_version_or_empty>" for a crate on crates.io.
query_crates_io() {
  local crate="$1"
  local tmp_body
  tmp_body="$(mktemp)"
  local http_code
  http_code="$(curl -sS -o "$tmp_body" -w '%{http_code}' \
    --connect-timeout 10 --max-time 20 \
    -A "$USER_AGENT" \
    "https://crates.io/api/v1/crates/${crate}" || echo "000")"
  local published_ver=""
  if [[ "$http_code" == "200" ]]; then
    if command -v python3 >/dev/null 2>&1; then
      published_ver="$(python3 - "$tmp_body" <<'PY'
import json, sys
data = json.loads(open(sys.argv[1], encoding="utf-8").read())
crate = data.get("crate", {})
print(crate.get("max_stable_version") or crate.get("newest_version") or "")
PY
)"
    else
      published_ver="$(sed -nE 's/.*"max_stable_version":"([^"]*)".*/\1/p' "$tmp_body" | head -n 1)"
      if [[ -z "$published_ver" ]]; then
        published_ver="$(sed -nE 's/.*"newest_version":"([^"]*)".*/\1/p' "$tmp_body" | head -n 1)"
      fi
    fi
  fi
  rm -f "$tmp_body"
  printf '%s %s\n' "$http_code" "$published_ver"
}

version_exists_on_crates_io() {
  local crate="$1"
  local target_ver="$2"
  local tmp_body
  tmp_body="$(mktemp)"
  local http_code
  http_code="$(curl -sS -o "$tmp_body" -w '%{http_code}' \
    --connect-timeout 10 --max-time 20 \
    -A "$USER_AGENT" \
    "https://crates.io/api/v1/crates/${crate}" || echo "000")"
  local found="no"
  if [[ "$http_code" == "200" ]]; then
    if command -v python3 >/dev/null 2>&1; then
      found="$(python3 - "$tmp_body" "$target_ver" <<'PY'
import json, sys
data = json.loads(open(sys.argv[1], encoding="utf-8").read())
target = sys.argv[2]
versions = data.get("versions", [])
print("yes" if any(v.get("num") == target and not v.get("yanked") for v in versions) else "no")
PY
)"
    else
      if grep -qE "\"num\":\"${target_ver}\".*\"yanked\":false" "$tmp_body"; then
        found="yes"
      fi
    fi
  fi
  rm -f "$tmp_body"
  [[ "$found" == "yes" ]]
}

check_tarball() {
  local crate="$1"
  local tarball="target/package/${crate}-${VERSION}.crate"
  if [[ ! -f "$tarball" ]]; then
    echo "error: expected tarball missing: $tarball" >&2
    return 1
  fi
  local size
  size="$(wc -c < "$tarball")"
  if [[ "$size" -ge "$MAX_TARBALL_BYTES" ]]; then
    echo "error: tarball too large: $tarball (${size} B >= ${MAX_TARBALL_BYTES} B)" >&2
    return 1
  fi
  local prefix="${crate}-${VERSION}/"
  local has_readme=0
  local count=0
  while IFS= read -r entry; do
    [[ -z "$entry" ]] && continue
    count=$((count + 1))
    local rel="${entry#"$prefix"}"
    if [[ "$rel" == "README.md" ]]; then
      has_readme=1
    fi
    local base="${rel##*/}"
    local idx_name="Code_""Indexer.md"
    local rev_name="Code_""Review.md"
    if [[ "$base" == "AGENTS.md" || "$base" == "$idx_name" || "$base" == "$rev_name" ]]; then
      echo "error: forbidden file in $tarball: $rel" >&2
      return 1
    fi
    case "$rel" in
      tests/*|android/*)
        echo "error: forbidden directory entry in $tarball: $rel" >&2
        return 1
        ;;
    esac
  done < <(tar -tzf "$tarball")

  if [[ "$has_readme" -ne 1 ]]; then
    echo "error: missing README.md in $tarball" >&2
    return 1
  fi
  echo "tarball ok: ${crate}-${VERSION}.crate (${count} entries, ${size} B)"
}

run_dry_run() {
  echo "publish-crates: packaging ${#PUBLISH_ORDER[@]} crates (version ${VERSION})"
  local exclude_args=(
    --exclude mp_player
    --exclude m0_surface
    --exclude m2_arcade
    --exclude m4_hybrid_3d
  )
  local offline_flag=()
  local output=""
  if ! output="$(cargo package -j 1 --workspace --locked --no-verify "${exclude_args[@]}" "${offline_flag[@]}" 2>&1)"; then
    if grep -qiE "could not resolve|failed to download|network|dns|offline|failed to fetch|timed out|unable to access" <<< "$output"; then
      echo "publish-crates: registry unreachable; retrying workspace packaging with --offline"
      offline_flag=(--offline)
      cargo package -j 1 --workspace --locked --no-verify "${exclude_args[@]}" --offline
    else
      printf '%s\n' "$output" >&2
      exit 1
    fi
  else
    printf '%s\n' "$output"
  fi

  for crate in "${PUBLISH_ORDER[@]}"; do
    check_tarball "$crate"
  done

  if [[ "${#offline_flag[@]}" -gt 0 ]]; then
    echo "publish-crates: skipping workspace publish dry-run while offline (all ${#PUBLISH_ORDER[@]} tarballs verified)."
    return 0
  fi

  echo "publish-crates: running cargo publish --workspace --dry-run --locked"
  local ws_out
  if ! ws_out="$(cargo publish -j 1 --workspace --dry-run --locked 2>&1)"; then
    if grep -qiE "could not resolve|failed to download|network|dns|offline|failed to fetch|timed out|unable to access" <<< "$ws_out"; then
      echo "publish-crates: registry unreachable during workspace dry-run; all ${#PUBLISH_ORDER[@]} tarballs passed local checks."
      return 0
    fi
    printf '%s\n' "$ws_out" >&2
    exit 1
  fi
  printf '%s\n' "$ws_out"
  echo "publish-crates: dry-run passed for all ${#PUBLISH_ORDER[@]} crates."
}

run_publish() {
  if [[ -z "${CARGO_REGISTRY_TOKEN:-}" ]]; then
    echo "error: CARGO_REGISTRY_TOKEN is not set" >&2
    exit 1
  fi
  echo "publish-crates: publishing ${#PUBLISH_ORDER[@]} crates at version ${VERSION}"
  local crate attempt
  for crate in "${PUBLISH_ORDER[@]}"; do
    if version_exists_on_crates_io "$crate" "$VERSION"; then
      echo "publish-crates: skipping ${crate}@${VERSION} (already published)"
      continue
    fi
    attempt=1
    while true; do
      local pub_out=""
      if pub_out="$(cargo publish -j 1 -p "$crate" --locked 2>&1)"; then
        printf '%s\n' "$pub_out"
        break
      fi
      printf '%s\n' "$pub_out" >&2
      if [[ "$attempt" -lt 3 ]] && grep -qiE "429|too many requests|50[0234]|timeout|timed out|temporarily unavailable|connection reset" <<< "$pub_out"; then
        echo "publish-crates: transient error publishing ${crate} (attempt ${attempt}/3); retrying in 30s"
        sleep 30
        attempt=$((attempt + 1))
        continue
      fi
      echo "error: failed to publish ${crate}@${VERSION}" >&2
      exit 1
    done

    # Poll crates.io API until the newly published version is visible.
    local waited=0
    while [[ "$waited" -lt 120 ]]; do
      if version_exists_on_crates_io "$crate" "$VERSION"; then
        echo "publish-crates: confirmed ${crate}@${VERSION} visible on crates.io"
        break
      fi
      sleep 5
      waited=$((waited + 5))
    done
    if [[ "$DELAY_SECS" -gt 0 ]]; then
      sleep "$DELAY_SECS"
    fi
  done
  echo "publish-crates: all ${#PUBLISH_ORDER[@]} crates processed."
}

run_check_parity() {
  local is_strict="$STRICT"
  if [[ "${GITHUB_REF:-}" == refs/tags/v* ]]; then
    is_strict=1
  fi

  if [[ "$is_strict" -eq 1 && -n "${GITHUB_REF_NAME:-}" ]]; then
    local tag_ver="${GITHUB_REF_NAME#v}"
    if [[ "$tag_ver" != "$VERSION" ]]; then
      echo "error: tag version '${tag_ver}' does not match Cargo.toml workspace version '${VERSION}'" >&2
      exit 1
    fi
  fi

  read -r first_code first_ver <<< "$(query_crates_io "${PUBLISH_ORDER[0]}")"
  if [[ "$first_code" == "404" && "$is_strict" -eq 0 ]]; then
    echo "publish-crates: skipping parity check — '${PUBLISH_ORDER[0]}' is not yet published on crates.io (pre-first-publish, untagged ref)."
    exit 0
  fi
  if [[ "$first_code" != "200" && "$is_strict" -eq 0 ]]; then
    echo "publish-crates: skipping parity check — crates.io unreachable (HTTP ${first_code}) on untagged ref."
    exit 0
  fi

  local failures=0
  local mismatches=0
  for crate in "${PUBLISH_ORDER[@]}"; do
    read -r code pub_ver <<< "$(query_crates_io "$crate")"
    if [[ "$code" != "200" ]]; then
      echo "parity: ${crate} HTTP ${code} (expected ${VERSION})"
      failures=$((failures + 1))
      continue
    fi
    if [[ "$pub_ver" != "$VERSION" ]]; then
      echo "parity: ${crate} published=${pub_ver:-none} workspace=${VERSION}"
      mismatches=$((mismatches + 1))
    else
      echo "parity: ${crate}@${pub_ver} OK"
    fi
  done

  if [[ "$failures" -gt 0 || "$mismatches" -gt 0 ]]; then
    if [[ "$is_strict" -eq 1 ]]; then
      echo "error: crates.io parity check failed (http_failures=${failures}, version_mismatches=${mismatches})" >&2
      exit 1
    fi
    echo "warning: crates.io parity drift detected on untagged ref (http_failures=${failures}, version_mismatches=${mismatches})"
    exit 0
  fi
  echo "publish-crates: all ${#PUBLISH_ORDER[@]} crates match version ${VERSION} on crates.io."
}

case "$MODE" in
  dry-run) run_dry_run ;;
  publish) run_publish ;;
  check-parity) run_check_parity ;;
esac
