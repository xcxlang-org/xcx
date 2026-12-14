#!/bin/bash

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" &> /dev/null && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
DIST_DIR="$SCRIPT_DIR/dist/xcx-installer-macos"

XCX_VERSION="$(tr -d '[:space:]' < "$PROJECT_ROOT/lib/VERSION")"

echo "Building XCX macOS Distribution Package (v$XCX_VERSION)..."

rm -rf "$SCRIPT_DIR/dist"
mkdir -p "$DIST_DIR"

cp "$SCRIPT_DIR/install.sh" "$DIST_DIR/install.sh"
chmod +x "$DIST_DIR/install.sh"

if [ -f "$PROJECT_ROOT/target/release/xcx" ]; then
    cp "$PROJECT_ROOT/target/release/xcx" "$DIST_DIR/xcx"
else
    echo "Error: Could not find xcx binary! Run 'cargo build --release' first."
    exit 1
fi
chmod +x "$DIST_DIR/xcx"

xattr -d com.apple.quarantine "$DIST_DIR/xcx" 2>/dev/null || true

sh "$PROJECT_ROOT/packaging/copy_runtime_libraries.sh" "$PROJECT_ROOT/lib" "$DIST_DIR/lib"

mkdir -p "$DIST_DIR/resources"
cp "$PROJECT_ROOT/packaging/windows/resources/LICENSE.txt" "$DIST_DIR/resources/" 2>/dev/null || true
cp "$SCRIPT_DIR/README.txt" "$DIST_DIR/resources/" 2>/dev/null || true

echo "Creating tarball..."
cd "$SCRIPT_DIR/dist"
tar -czf "xcx-installer-macos-v$XCX_VERSION.tar.gz" "xcx-installer-macos"

echo "Package successfully built at: $SCRIPT_DIR/dist/xcx-installer-macos-v$XCX_VERSION.tar.gz"
