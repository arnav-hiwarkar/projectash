#!/bin/sh
# Install the projectash binary from a GitHub release.
#
#   curl -fsSL https://raw.githubusercontent.com/arnav-hiwarkar/projectash/main/install.sh | sh
#
# Environment:
#   PROJECTASH_INSTALL_DIR  where to put the binary (default: $HOME/.local/bin)
#   PROJECTASH_VERSION      a release tag such as v0.1.0 (default: the latest release)
# shellcheck disable=SC2016,SC2088  # $PATH, $(...) and ~ are printed literally on purpose
set -eu

REPO="arnav-hiwarkar/projectash"
BIN="projectash"

err() {
	printf 'install.sh: error: %s\n' "$1" >&2
	exit 1
}

need() {
	command -v "$1" >/dev/null 2>&1 || err "'$1' is required but not found; install it and re-run"
}

need curl
need tar
need uname
need mktemp

os=$(uname -s)
arch=$(uname -m)
case "$os" in
Darwin) os_part="apple-darwin" ;;
Linux) os_part="unknown-linux-musl" ;;
*) err "unsupported OS '$os'; projectash supports macOS and Linux only" ;;
esac
case "$arch" in
x86_64 | amd64) arch_part="x86_64" ;;
arm64 | aarch64) arch_part="aarch64" ;;
*) err "unsupported architecture '$arch'; projectash ships x86_64 and aarch64 builds only" ;;
esac
if [ "$os_part" = "apple-darwin" ] && [ "$arch_part" = "x86_64" ]; then
  # A Rosetta shell on Apple Silicon reports x86_64; the hardware decides.
  if [ "$(sysctl -n hw.optional.arm64 2>/dev/null || echo 0)" = "1" ]; then
    arch_part="aarch64"
  else
    err "Intel Macs aren't supported by the release builds (Apple Silicon only); build from source: cargo install --git https://github.com/${REPO}"
  fi
fi
target="${arch_part}-${os_part}"
asset="${BIN}-${target}.tar.gz"

version="${PROJECTASH_VERSION:-}"
if [ -n "$version" ]; then
	base="https://github.com/${REPO}/releases/download/${version}"
else
	base="https://github.com/${REPO}/releases/latest/download"
fi

if command -v sha256sum >/dev/null 2>&1; then
	sha_cmd="sha256sum"
elif command -v shasum >/dev/null 2>&1; then
	sha_cmd="shasum -a 256"
else
	err "need sha256sum or shasum to verify the download"
fi

install_dir="${PROJECTASH_INSTALL_DIR:-$HOME/.local/bin}"

tmp=$(mktemp -d 2>/dev/null || mktemp -d -t projectash)
trap 'rm -rf "$tmp"' EXIT INT TERM

printf 'Downloading %s (%s)\n' "$asset" "${version:-latest}"
curl --proto '=https' --tlsv1.2 -fsSL "${base}/${asset}" -o "${tmp}/${asset}" ||
	err "download failed: ${base}/${asset} (check the version and platform, or build from source with Rust 1.95+: cargo install --locked --git https://github.com/${REPO} projectash)"
curl --proto '=https' --tlsv1.2 -fsSL "${base}/${asset}.sha256" -o "${tmp}/${asset}.sha256" ||
	err "download failed: ${base}/${asset}.sha256"

expected=$(cut -d ' ' -f 1 <"${tmp}/${asset}.sha256")
actual=$(cd "$tmp" && $sha_cmd "$asset" | cut -d ' ' -f 1)
if [ -z "$expected" ] || [ "$expected" != "$actual" ]; then
	err "checksum mismatch for ${asset} (expected ${expected:-nothing}, got ${actual}); not installing"
fi
echo "Checksum OK"

tar -xzf "${tmp}/${asset}" -C "$tmp"
src="${tmp}/${BIN}-${target}/${BIN}"
[ -f "$src" ] || err "archive ${asset} does not contain ${BIN}-${target}/${BIN}"

mkdir -p "$install_dir" || err "cannot create ${install_dir}; set PROJECTASH_INSTALL_DIR to a writable directory"
if ! { cp "$src" "${install_dir}/${BIN}.tmp" && chmod 755 "${install_dir}/${BIN}.tmp" &&
	mv "${install_dir}/${BIN}.tmp" "${install_dir}/${BIN}"; }; then
	err "cannot write ${install_dir}/${BIN}; set PROJECTASH_INSTALL_DIR to a writable directory"
fi

printf 'Installed %s to %s\n' "$BIN" "${install_dir}/${BIN}"

case ":${PATH}:" in
*":${install_dir}:"*) ;;
*) printf '\n%s is not on your PATH. Add this to your shell rc file:\n  export PATH="%s:$PATH"\n' "$install_dir" "$install_dir" ;;
esac

shell_name=$(basename "${SHELL:-sh}")
case "$shell_name" in
zsh) rc="~/.zshrc" init='eval "$(projectash shell-init zsh)"' ;;
bash) rc="~/.bashrc" init='eval "$(projectash shell-init bash)"' ;;
fish) rc="~/.config/fish/config.fish" init='projectash shell-init fish | source' ;;
*) rc="your shell rc file" init='eval "$(projectash shell-init zsh)"   # or bash / fish' ;;
esac
printf '\nFor the pa shortcut and completions, add this to %s:\n  %s\n' "$rc" "$init"
printf '\nThen run: projectash setup\n'
