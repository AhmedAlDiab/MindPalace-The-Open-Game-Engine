#!/bin/sh
# Lightweight installer for prebuilt MindPalace `mp` binaries (Linux x64, macOS arm64).
set -eu

MP_REPO="${MP_REPO:-AhmedAlDiab/MindPalace-The-Open-Game-Engine}"
MP_VERSION="${MP_VERSION:-latest}"
MP_INSTALL_DIR="${MP_INSTALL_DIR:-${HOME}/.local/bin}"

die() {
  printf 'install.sh: %s\n' "$*" >&2
  exit 1
}

os="$(uname -s)"
arch="$(uname -m)"
case "${os}:${arch}" in
  Linux:x86_64|Linux:amd64) slug="linux-x64" ;;
  Darwin:arm64|Darwin:aarch64) slug="macos-arm64" ;;
  *) die "unsupported platform ${os}/${arch} (supported: linux-x64, macos-arm64)" ;;
esac

command -v curl >/dev/null 2>&1 || die "curl is required"
command -v tar >/dev/null 2>&1 || die "tar is required"

if [ "$MP_VERSION" = "latest" ]; then
  tag="$(curl -fsSL "https://api.github.com/repos/${MP_REPO}/releases/latest" 2>/dev/null | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1 || true)"
  if [ -z "$tag" ]; then
    # Fallback when the GitHub REST API rate-limits (HTTP 403/429).
    location="$(curl -fsSI "https://github.com/${MP_REPO}/releases/latest" 2>/dev/null | tr -d '\r' | sed -n 's/^[Ll]ocation:[[:space:]]*//p' | head -n 1 || true)"
    case "$location" in
      */releases/tag/*) tag="${location##*/releases/tag/}" ;;
    esac
  fi
  [ -n "$tag" ] || die "could not resolve latest release tag from ${MP_REPO}"
else
  tag="$MP_VERSION"
fi
base_url="https://github.com/${MP_REPO}/releases/download/${tag}"

archive="mp-${tag}-${slug}.tar.gz"
tmp_dir="$(mktemp -d)"
trap 'rm -rf "$tmp_dir"' EXIT

printf 'Downloading %s from %s...\n' "$archive" "$MP_REPO"
curl -fsSL "${base_url}/${archive}" -o "${tmp_dir}/${archive}"
curl -fsSL "${base_url}/SHA256SUMS.txt" -o "${tmp_dir}/SHA256SUMS.txt"

expected="$(grep -F "  ${archive}" "${tmp_dir}/SHA256SUMS.txt" | awk '{print $1}' | head -n 1)"
[ -n "$expected" ] || die "checksum for ${archive} not found in SHA256SUMS.txt"

if command -v sha256sum >/dev/null 2>&1; then
  actual="$(sha256sum "${tmp_dir}/${archive}" | awk '{print $1}')"
elif command -v shasum >/dev/null 2>&1; then
  actual="$(shasum -a 256 "${tmp_dir}/${archive}" | awk '{print $1}')"
else
  die "sha256sum or shasum is required to verify download integrity"
fi

[ "$expected" = "$actual" ] || die "SHA-256 mismatch for ${archive}: expected ${expected}, got ${actual}"

mkdir -p "$MP_INSTALL_DIR"
tar -xzf "${tmp_dir}/${archive}" -C "$tmp_dir"
[ -f "${tmp_dir}/mp" ] || die "archive did not contain mp binary"
chmod 0755 "${tmp_dir}/mp"
mv "${tmp_dir}/mp" "${MP_INSTALL_DIR}/mp"

printf 'Installed mp to %s/mp\n' "$MP_INSTALL_DIR"
case ":${PATH}:" in
  *":${MP_INSTALL_DIR}:"*) ;;
  *) printf 'Add to PATH: export PATH="%s:$PATH"\n' "$MP_INSTALL_DIR" ;;
esac
"${MP_INSTALL_DIR}/mp" --version
