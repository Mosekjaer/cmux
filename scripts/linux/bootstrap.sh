#!/usr/bin/env bash
# Builds the cmux-tui engine and the Tallymux GTK frontend on Linux.
#
# One-time system packages (needs sudo, not run from here):
#   sudo apt install clang libclang-dev libsqlite3-dev \
#     libgtk-4-dev libadwaita-1-dev libwebkitgtk-6.0-dev
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
zig_version="0.16.0"
zig_dir="$HOME/.local/zig-$zig_version"

for package in gtk4 libadwaita-1; do
  pkg-config --exists "$package" || {
    echo "missing development package for $package; see the header of $0" >&2
    exit 1
  }
done

# libghostty-vt needs exactly this Zig; distribution packages carry others.
if [ ! -x "$zig_dir/zig" ]; then
  mkdir -p "$zig_dir"
  curl -fsSL "https://ziglang.org/download/$zig_version/zig-x86_64-linux-$zig_version.tar.xz" \
    | tar -xJ -C "$zig_dir" --strip-components=1
fi
# Ghostty's build script runs `zig env` through PATH, so ZIG alone is not enough.
export PATH="$zig_dir:$PATH" ZIG="$zig_dir/zig"

git -C "$root" submodule update --init --depth 1 ghostty

# Zig fetches its dependencies in parallel and that fails with
# TlsInitializationFailed on this toolchain; one at a time works, and the
# packages land in Zig's global cache where the build finds them.
while read -r url; do
  [ -n "$url" ] && (cd "$root/ghostty" && zig fetch "$url" >/dev/null)
done < "$root/ghostty/build.zig.zon.txt"

cargo build --release --manifest-path "$root/cmux-tui/Cargo.toml" -p cmux-tui -p cmux-gtk
echo "built: $root/cmux-tui/target/release/{cmux-tui,cmux-tui-hook,tallymux}"
