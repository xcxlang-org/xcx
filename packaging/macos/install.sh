#!/bin/bash

set -e

confirm() {
    local prompt="$1" default="$2" answer options
    if [ "$default" = y ]; then options="Y/n/q"; else options="y/N/q"; fi
    while true; do
        printf '%s [%s]: ' "$prompt" "$options"
        if ! IFS= read -r answer; then
            printf '\nInstallation aborted: input closed.\n' >&2
            exit 1
        fi
        case "${answer:-$default}" in
            [yY]|[yY][eE][sS]) return 0 ;;
            [nN]|[nN][oO]) return 1 ;;
            [qQ]) printf 'Installation aborted by user.\n'; exit 0 ;;
            *) printf 'Enter y, n, or q to quit.\n' ;;
        esac
    done
}

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" &> /dev/null && pwd)"

INSTALL_DIR="$HOME/.xcx"
INSTALL_BIN_DIR="$INSTALL_DIR/bin"
INSTALL_LIB_DIR="$INSTALL_DIR/lib"
USER_BIN_DIR="$HOME/.xcx/bin"

if [ ! -f "$SCRIPT_DIR/xcx" ]; then
    printf 'Could not find xcx binary at %s/xcx. Installation cannot proceed.\n' "$SCRIPT_DIR" >&2
    exit 1
fi

printf 'XCX Compiler Ecosystem Setup (macOS)\n\n'
printf 'Press Enter to accept the displayed default, or q to quit.\n\n'

LICENSE_FILE="$SCRIPT_DIR/resources/LICENSE.txt"
if [ -f "$LICENSE_FILE" ]; then
    cat "$LICENSE_FILE"
    printf '\n'
    if ! confirm "Do you accept the terms of the License Agreement?" n; then
        echo "Installation aborted by user (License rejected)."
        exit 0
    fi
fi

printf '\nXCX Compiler Core is required and will always be installed.\n'
INSTALL_PAX=false
INSTALL_MATH=false
INSTALL_DOC=false
INSTALL_SHELLRC=false
if confirm "Install PAX Package Manager?" y; then INSTALL_PAX=true; fi
if confirm "Install Math Standard Library?" y; then INSTALL_MATH=true; fi
if confirm "Install Offline Documentation?" y; then INSTALL_DOC=true; fi
if confirm "Add $USER_BIN_DIR to PATH in your shell rc file?" y; then INSTALL_SHELLRC=true; fi

SUMMARY="Setup is now ready to begin installing XCX on your computer.\n\nDestination location:\n  $INSTALL_DIR\n\nSelected components:\n  XCX Compiler Core"
if [ "$INSTALL_PAX" = true ]; then SUMMARY="$SUMMARY\n  PAX Package Manager"; fi
if [ "$INSTALL_MATH" = true ]; then SUMMARY="$SUMMARY\n  Math Standard Library"; fi
if [ "$INSTALL_DOC" = true ]; then SUMMARY="$SUMMARY\n  Offline Documentation"; fi
SUMMARY="$SUMMARY\n\nAdditional tasks:"
if [ "$INSTALL_SHELLRC" = true ]; then
    SUMMARY="$SUMMARY\n  Add $USER_BIN_DIR to PATH"
else
    SUMMARY="$SUMMARY\n  (None)"
fi

printf '\n%b\n\n' "$SUMMARY"
if ! confirm "Begin installation?" n; then
    echo "Installation aborted by user."
    exit 0
fi

printf '\nInstalling XCX...\n'

mkdir -p "$INSTALL_BIN_DIR"
mkdir -p "$INSTALL_LIB_DIR"

cp "$SCRIPT_DIR/xcx" "$INSTALL_BIN_DIR/"
chmod +x "$INSTALL_BIN_DIR/xcx"

xattr -d com.apple.quarantine "$INSTALL_BIN_DIR/xcx" 2>/dev/null || true

if [ "$INSTALL_PAX" = true ] && [ -d "$SCRIPT_DIR/lib/pax" ]; then
    cp -r "$SCRIPT_DIR/lib/pax" "$INSTALL_LIB_DIR/"
fi
if [ -f "$SCRIPT_DIR/lib/VERSION" ]; then
    cp "$SCRIPT_DIR/lib/VERSION" "$INSTALL_LIB_DIR/"
fi

if [ "$INSTALL_MATH" = true ] && [ -d "$SCRIPT_DIR/lib/mathlib" ]; then
    cp -r "$SCRIPT_DIR/lib/mathlib" "$INSTALL_LIB_DIR/"
fi

if [ "$INSTALL_DOC" = true ] && [ -d "$SCRIPT_DIR/lib/explainer" ]; then
    cp -r "$SCRIPT_DIR/lib/explainer" "$INSTALL_LIB_DIR/"
fi

if [ -d "$SCRIPT_DIR/resources" ]; then
    cp "$SCRIPT_DIR/resources/LICENSE.txt" "$INSTALL_DIR/" 2>/dev/null || true
    cp "$SCRIPT_DIR/resources/README.txt" "$INSTALL_DIR/" 2>/dev/null || true
fi

if [ "$INSTALL_SHELLRC" = true ]; then
    SHELL_RC=""
    case "$SHELL" in
        */zsh) SHELL_RC="$HOME/.zshrc" ;;
        */bash) SHELL_RC="$HOME/.bash_profile" ;;
        *) SHELL_RC="$HOME/.profile" ;;
    esac

    PATH_LINE="export PATH=\"$USER_BIN_DIR:\$PATH\""
    PATH_PRESENT=false
    if [ -f "$SHELL_RC" ]; then
        while IFS= read -r line || [ -n "$line" ]; do
            if [ "$line" = "$PATH_LINE" ]; then
                PATH_PRESENT=true
                break
            fi
        done < "$SHELL_RC"
    fi
    if [ "$PATH_PRESENT" = false ]; then
        printf '\n%s\n' "$PATH_LINE" >> "$SHELL_RC"
    fi
fi

cat > "$INSTALL_DIR/uninstall.sh" <<EOF
#!/bin/bash
set -e
while true; do
    printf 'Remove XCX and all of its components? [y/N]: '
    if ! IFS= read -r answer; then
        printf '\\nUninstallation aborted: input closed.\\n' >&2
        exit 1
    fi
    case "\$answer" in
        [yY]|[yY][eE][sS]) break ;;
        ""|[nN]|[nN][oO]) exit 0 ;;
        *) printf 'Enter y or n.\\n' ;;
    esac
done

echo "Uninstalling XCX..."
rm -rf "$INSTALL_DIR"

printf 'XCX Compiler Ecosystem was successfully removed from your computer.\\nThe PATH entry in your shell rc file was not removed; remove it manually if desired.\\n'
EOF
chmod +x "$INSTALL_DIR/uninstall.sh"

printf '\nXCX installation complete.\nInstalled to: %s\nExecutable in: %s\nRestart your terminal if you added XCX to PATH.\n' "$INSTALL_DIR" "$USER_BIN_DIR"
