#!/bin/sh
set -e

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
DIST_DIR="$SCRIPT_DIR/dist/xcx-installer-freebsd"

XCX_VERSION="$(tr -d '[:space:]' < "$PROJECT_ROOT/lib/VERSION")"

echo "Building XCX FreeBSD Distribution Package (v$XCX_VERSION)..."

rm -rf "$SCRIPT_DIR/dist"
mkdir -p "$DIST_DIR"

cp "$SCRIPT_DIR/install.sh" "$DIST_DIR/"
chmod +x "$DIST_DIR/install.sh"

if [ -f "$PROJECT_ROOT/target/release/xcx" ]; then
    cp "$PROJECT_ROOT/target/release/xcx" "$DIST_DIR/xcx"
else
    echo "Error: Could not find xcx binary! Run 'cargo build --release' first."
    exit 1
fi
chmod +x "$DIST_DIR/xcx"

sh "$PROJECT_ROOT/packaging/copy_runtime_libraries.sh" "$PROJECT_ROOT/lib" "$DIST_DIR/lib"

mkdir -p "$DIST_DIR/resources"
cp "$PROJECT_ROOT/packaging/windows/resources/LICENSE.txt" "$DIST_DIR/resources/" 2>/dev/null || true
cp "$SCRIPT_DIR/README.txt" "$DIST_DIR/resources/" 2>/dev/null || true

echo "Creating tarball..."
cd "$SCRIPT_DIR/dist"
tar -czf "xcx-installer-freebsd-v$XCX_VERSION.tar.gz" "xcx-installer-freebsd"

echo "Package successfully built at: $SCRIPT_DIR/dist/xcx-installer-freebsd-v$XCX_VERSION.tar.gz"
