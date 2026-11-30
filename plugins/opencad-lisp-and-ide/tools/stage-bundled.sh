#!/usr/bin/env bash
# Build the in-tree OpenCAD LISP & IDE plugin (lean cdylib + OCIDE GUI)
# and stage a complete bundled plugin package.
set -euo pipefail

if [[ $# -lt 1 ]]; then
  echo "usage: $0 <stage directory> [--debug] [--target <triple>]" >&2
  exit 2
fi

mkdir -p "$1"
stage_dir=$(cd "$1" && pwd)
shift

profile=release
target=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --debug) profile=debug; shift ;;
    --target)
      [[ $# -ge 2 ]] || { echo "--target requires a triple" >&2; exit 2; }
      target=$2
      shift 2
      ;;
    *) echo "unknown option: $1" >&2; exit 2 ;;
  esac
done

plugin_dir=$(cd "$(dirname "$0")/.." && pwd)
cd "$plugin_dir"

# Determine target platform from --target triple when cross-compiling, or host OS otherwise.
is_linux=false
if [[ -n $target ]]; then
  case "$target" in
    *windows*)
      src_lib="opencad_lisp.dll"
      dst_lib="opencad.lisp_and_ide.dll"
      exe_ext=".exe"
      ;;
    *apple-darwin*)
      src_lib="libopencad_lisp.dylib"
      dst_lib="opencad.lisp_and_ide.dylib"
      exe_ext=""
      ;;
    *linux*)
      src_lib="libopencad_lisp.so"
      dst_lib="opencad.lisp_and_ide.so"
      exe_ext=""
      is_linux=true
      ;;
    *)
      echo "unsupported target triple: $target" >&2
      exit 2
      ;;
  esac
else
  case "$(uname -s)" in
    Darwin)
      src_lib="libopencad_lisp.dylib"
      dst_lib="opencad.lisp_and_ide.dylib"
      exe_ext=""
      ;;
    Linux)
      src_lib="libopencad_lisp.so"
      dst_lib="opencad.lisp_and_ide.so"
      exe_ext=""
      is_linux=true
      ;;
    MINGW*|MSYS*|CYGWIN*)
      src_lib="opencad_lisp.dll"
      dst_lib="opencad.lisp_and_ide.dll"
      exe_ext=".exe"
      ;;
    *)
      echo "unsupported platform: $(uname -s)" >&2
      exit 2
      ;;
  esac
fi

if [[ $is_linux == true ]]; then
  export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-rpath,\$ORIGIN -C link-arg=-Wl,-z,origin"
fi

common_args=(build --locked)
[[ $profile == release ]] && common_args+=(--release)
[[ -n $target ]] && common_args+=(--target "$target")

# 1. Build lean plugin dynamic library (without iced GUI dependencies)
cargo "${common_args[@]}" --lib

# 2. Build standalone OCIDE GUI executable
cargo "${common_args[@]}" --bin opencad_lisp_ide --features ide-gui

target_dir="$plugin_dir/target"
[[ -n $target ]] && target_dir="$target_dir/$target"
source_library="$target_dir/$profile/$src_lib"
source_ide="$target_dir/$profile/opencad_lisp_ide${exe_ext}"

[[ -f $source_library ]] || { echo "build did not produce $source_library" >&2; exit 1; }
[[ -f $source_ide ]] || { echo "build did not produce $source_ide" >&2; exit 1; }

mkdir -p "$stage_dir"
cp "$source_library" "$stage_dir/$dst_lib"
cp "$source_ide" "$stage_dir/opencad_lisp_ide${exe_ext}"
cp "$plugin_dir/plugin.toml" "$stage_dir/plugin.toml"
rm -rf "$stage_dir/tutorials"
cp -R "$plugin_dir/tutorials" "$stage_dir/tutorials"

echo "Staged bundled OpenCAD LISP & IDE plugin in $stage_dir"
