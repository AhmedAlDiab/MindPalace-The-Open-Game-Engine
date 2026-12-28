#!/usr/bin/env bash
# Verify bit-identical determinism hashes across the 2x2 compiler x profile matrix:
#   Toolchains: 1.96.0 (MSRV), 1.100.1 (CI)
#   Profiles:   debug, release
# Runs targeted builds only (no full fat-LTO workspace release rebuild).

set -euo pipefail

export CARGO_INCREMENTAL=0
export CXX="${CXX:-g++}"

WORK_ROOT=$(mktemp -d /tmp/mp-det-XXXXXX)
cleanup() {
  rm -rf "$WORK_ROOT"
}
trap cleanup EXIT

if [[ -n "${MP_DETERMINISM_TOOLCHAINS:-}" ]]; then
  read -r -a TOOLCHAINS <<< "$MP_DETERMINISM_TOOLCHAINS"
else
  TOOLCHAINS=(1.96.0 1.100.1)
fi
PROFILES=(debug release)

M2_INPUT_HASH="ed1947465865795a"
M2_NOINPUT_HASH="f55156021c8928ca"
SCAFFOLD_HASH="04f1d8d81584f121"
PHYSICS_HASH="fa0e4d70d541df7e"
SCRIPT_HASH="a323325b725f8342"
SCENE_COMP_HASH="9e9b590658d43904"

assert_file_locks_hash() {
  local file="$1"
  local expected="$2"
  grep -qF "\"$expected\"" "$file" || {
    printf 'FAIL: %s does not lock expected hash %s\n' "$file" "$expected" >&2
    exit 1
  }
}

assert_file_locks_hash "crates/mp_physics_2d/tests/physics_integration.rs" "$PHYSICS_HASH"
assert_file_locks_hash "crates/mp_script/tests/determinism.rs" "$SCRIPT_HASH"
assert_file_locks_hash "crates/mp_runtime/tests/snapshot_components.rs" "$SCENE_COMP_HASH"

extract_state_hash() {
  sed -nE 's/.*"state_hash"[[:space:]]*:[[:space:]]*"([^"]+)".*/\1/p' | head -n 1
}

check_sim_hash() {
  local label="$1"
  local expected="$2"
  shift 2
  local json_out actual
  json_out="$("$@")"
  actual="$(printf '%s' "$json_out" | extract_state_hash)"
  if [[ "$actual" != "$expected" ]]; then
    printf 'FAIL: %s expected %s, got %s\n' "$label" "$expected" "$actual" >&2
    exit 1
  fi
  printf '%s' "$actual"
}

printf "%-10s %-8s %-18s %-18s %-18s %-18s %-18s %-18s\n" \
  "Toolchain" "Profile" "m2_input" "m2_no_input" "scaffold" "mp_physics_2d" "mp_script" "mp_runtime_scene"
printf "%-10s %-8s %-18s %-18s %-18s %-18s %-18s %-18s\n" \
  "---------" "-------" "----------------" "----------------" "----------------" "----------------" "----------------" "----------------"

for tc in "${TOOLCHAINS[@]}"; do
  for prof in "${PROFILES[@]}"; do
    prof_flag=""
    if [[ "$prof" == "release" ]]; then
      prof_flag="--release"
    fi

    # 1. m2_arcade with test-input.json
    got_m2_input=$(check_sim_hash "m2_input ($tc/$prof)" "$M2_INPUT_HASH" \
      cargo +"$tc" run -q -j 1 -p mindpalace-cli $prof_flag --locked -- \
        sim examples/m2_arcade --ticks 600 --seed 42 \
        --input examples/m2_arcade/test-input.json \
        --expect "$M2_INPUT_HASH" --json)

    # 2. m2_arcade without replay input
    got_m2_noinput=$(check_sim_hash "m2_no_input ($tc/$prof)" "$M2_NOINPUT_HASH" \
      cargo +"$tc" run -q -j 1 -p mindpalace-cli $prof_flag --locked -- \
        sim examples/m2_arcade --ticks 600 --seed 42 \
        --expect "$M2_NOINPUT_HASH" --json)

    # 3. Fresh 2d-arcade scaffold
    scaffold_dir="$WORK_ROOT/scaffold-${tc}-${prof}"
    cargo +"$tc" run -q -j 1 -p mindpalace-cli $prof_flag --locked -- \
      new "$scaffold_dir" --template 2d-arcade --json >/dev/null
    got_scaffold=$(check_sim_hash "scaffold ($tc/$prof)" "$SCAFFOLD_HASH" \
      cargo +"$tc" run -q -j 1 -p mindpalace-cli $prof_flag --locked -- \
        sim "$scaffold_dir" --ticks 600 --seed 42 --date 2026-01-01 \
        --expect "$SCAFFOLD_HASH" --json)

    # 4. mp_physics_2d locked 600-tick world_hash
    physics_output=$(cargo +"$tc" test -j 1 $prof_flag -p mindpalace-physics-2d \
      --test physics_integration locked_600_tick --locked -- --test-threads=1 --format pretty --color never)
    physics_count=$(printf '%s\n' "$physics_output" | grep -Fxc 'test locked_600_tick_world_hash_is_compiler_and_profile_invariant ... ok' || true)
    [[ "$physics_count" -eq 1 ]] || { printf 'FAIL: expected exactly one physics locked_600_tick success, got %s\n' "$physics_count" >&2; exit 1; }

    # 5. mp_script locked 600-tick Luau state_hash
    script_output=$(cargo +"$tc" test -j 1 $prof_flag -p mindpalace-script \
      --test determinism locked_600_tick --locked -- --test-threads=1 --format pretty --color never)
    script_count=$(printf '%s\n' "$script_output" | grep -Fxc 'test locked_600_tick_luau_state_hash_is_compiler_and_profile_invariant ... ok' || true)
    [[ "$script_count" -eq 1 ]] || { printf 'FAIL: expected exactly one script locked_600_tick success, got %s\n' "$script_count" >&2; exit 1; }

    # 6. mp_runtime locked 600-tick Collider2d + Material2d scene state_hash
    scene_output=$(cargo +"$tc" test -j 1 $prof_flag -p mindpalace-runtime \
      --test snapshot_components locked_600_tick --locked -- --test-threads=1 --format pretty --color never)
    scene_count=$(printf '%s\n' "$scene_output" | grep -Fxc 'test locked_600_tick_collider_material_scene_hash_is_compiler_and_profile_invariant ... ok' || true)
    [[ "$scene_count" -eq 1 ]] || { printf 'FAIL: expected exactly one mp_runtime locked_600_tick success, got %s\n' "$scene_count" >&2; exit 1; }

    printf "%-10s %-8s %-18s %-18s %-18s %-18s %-18s %-18s\n" \
      "$tc" "$prof" "$got_m2_input" "$got_m2_noinput" "$got_scaffold" "$PHYSICS_HASH" "$SCRIPT_HASH" "$SCENE_COMP_HASH"
  done
done

cells=$(( ${#TOOLCHAINS[@]} * ${#PROFILES[@]} ))
checks=$(( cells * 6 ))
echo "PASS: all $cells compiler x profile cells match all 6 locked determinism hashes ($checks/$checks)."
