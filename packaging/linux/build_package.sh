#!/bin/bash

set -euo pipefail

ARCHITECTURE=""
while [ "$#" -gt 0 ]; do
    case "$1" in
        --help|-h)
            printf '%s\n' 'Usage: bash build_package.sh [--architecture amd64|arm64]'
            exit 0 ;;
        --architecture)
            if [ "$#" -lt 2 ] || [ -z "$2" ]; then
                printf 'Missing architecture value.\n' >&2
                exit 2
            fi
            ARCHITECTURE="$2"
            shift 2 ;;
        *) printf 'Unknown argument: %s\n' "$1" >&2; exit 2 ;;
    esac
done

if [ "$(uname -s)" != Linux ]; then
    printf 'Linux packages must be built on native Linux.\n' >&2
    exit 2
fi
case "$(uname -m)" in
    x86_64) NATIVE_ARCHITECTURE=amd64; BINARY_ARCHITECTURE=x86_64 ;;
    aarch64) NATIVE_ARCHITECTURE=arm64; BINARY_ARCHITECTURE=aarch64 ;;
    *) printf 'Unsupported native Linux architecture.\n' >&2; exit 2 ;;
esac
ARCHITECTURE="${ARCHITECTURE:-$NATIVE_ARCHITECTURE}"
if [ "$ARCHITECTURE" != "$NATIVE_ARCHITECTURE" ]; then
    printf 'Requested architecture must match the native Linux host.\n' >&2
    exit 2
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" &> /dev/null && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
DIST_DIR="$SCRIPT_DIR/dist/xcx-installer-linux"

XCX_VERSION="$(tr -d '[:space:]' < "$PROJECT_ROOT/lib/VERSION")"
ARCHIVE_NAME="xcx-installer-linux-$ARCHITECTURE-v$XCX_VERSION.tar.gz"

if [ ! -f "$PROJECT_ROOT/target/release/xcx" ]; then
    printf 'Could not find xcx binary. Run cargo build --release first.\n' >&2
    exit 1
fi
if [ "$("$PROJECT_ROOT/target/release/xcx" --version)" != "xcx $XCX_VERSION (linux/$BINARY_ARCHITECTURE)" ]; then
    printf 'Binary version/platform does not match this native package.\n' >&2
    exit 1
fi

echo "Building XCX Linux $ARCHITECTURE Distribution Package (v$XCX_VERSION)..."

rm -rf "$DIST_DIR"
mkdir -p "$DIST_DIR"

cp "$SCRIPT_DIR/install.sh" "$DIST_DIR/"
chmod +x "$DIST_DIR/install.sh"

cp "$PROJECT_ROOT/target/release/xcx" "$DIST_DIR/xcx"
chmod +x "$DIST_DIR/xcx"

sh "$PROJECT_ROOT/packaging/copy_runtime_libraries.sh" "$PROJECT_ROOT/lib" "$DIST_DIR/lib"

mkdir -p "$DIST_DIR/resources"
cp -r "$PROJECT_ROOT/packaging/windows/resources/icons" "$DIST_DIR/resources/"
cp "$PROJECT_ROOT/packaging/windows/resources/LICENSE.txt" "$DIST_DIR/resources/"
cp "$SCRIPT_DIR/README.txt" "$DIST_DIR/resources/"

echo "Creating tarball..."
cd "$SCRIPT_DIR/dist"
tar -czf "$ARCHIVE_NAME" "xcx-installer-linux"

echo "Package successfully built at: $SCRIPT_DIR/dist/$ARCHIVE_NAME"
