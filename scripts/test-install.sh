#!/bin/sh
# Exercise install.sh against local release assets without a network or a real home.
set -eu
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT INT TERM
export HOME="$tmp/home" PATH="$tmp:$PATH" PROJECTASH_INSTALL_DIR="$tmp/installed cli"
export ASSETS="$tmp/assets" TARGET="$1"
mkdir -p "$ASSETS" "$HOME"
name="projectash-$TARGET"
cp "$2/$name.tar.gz" "$2/$name.tar.gz.sha256" "$ASSETS"
cat > "$tmp/uname" <<'STUB'
#!/bin/sh
case "$1:$TARGET" in
    -s:*-apple-darwin) echo Darwin ;;
    -s:*-linux-musl) echo Linux ;;
    -m:*) echo "${TARGET%%-*}" ;;
    *) exit 1 ;;
esac
STUB
cat > "$tmp/curl" <<'STUB'
#!/bin/sh
set -eu
while [ "$#" -gt 0 ]; do
    case "$1" in
        https://github.com/arnav-hiwarkar/projectash/releases/*) file=${1##*/} ;;
        -o) shift; cp "$ASSETS/$file" "$1"; exit ;;
    esac
    shift
done
exit 1
STUB
chmod +x "$tmp/uname" "$tmp/curl"
PROJECTASH_VERSION='' sh install.sh
bin="$PROJECTASH_INSTALL_DIR/projectash"
test -x "$bin"
tar -xzf "$ASSETS/$name.tar.gz" -C "$tmp"
cmp "$bin" "$tmp/$name/projectash"
printf 'tamper' >> "$ASSETS/$name.tar.gz"
if PROJECTASH_VERSION=v0.1.0 sh install.sh > "$tmp/log" 2>&1; then
    echo 'installer accepted corrupt archive' >&2
    exit 1
fi
grep -q 'checksum mismatch' "$tmp/log"
cmp "$bin" "$tmp/$name/projectash"
