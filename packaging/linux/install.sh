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

INSTALL_DIR="$HOME/.local/share/xcx"
INSTALL_BIN_DIR="$INSTALL_DIR/bin"
INSTALL_LIB_DIR="$INSTALL_DIR/lib"
USER_BIN_DIR="$HOME/.local/bin"

if [ ! -f "$SCRIPT_DIR/xcx" ]; then
    printf 'Could not find xcx binary at %s/xcx. Installation cannot proceed.\n' "$SCRIPT_DIR" >&2
    exit 1
fi

printf 'XCX Compiler Ecosystem Setup (Linux)\n\n'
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
INSTALL_MIME=false
if confirm "Install PAX Package Manager?" y; then INSTALL_PAX=true; fi
if confirm "Install Math Standard Library?" y; then INSTALL_MATH=true; fi
if confirm "Install Offline Documentation?" y; then INSTALL_DOC=true; fi
if confirm "Register file association (.xcx) and icon?" y; then INSTALL_MIME=true; fi

SUMMARY="Setup is now ready to begin installing XCX on your computer.\n\nDestination location:\n  $INSTALL_DIR\n\nSelected components:\n  XCX Compiler Core"
if [ "$INSTALL_PAX" = true ]; then SUMMARY="$SUMMARY\n  PAX Package Manager"; fi
if [ "$INSTALL_MATH" = true ]; then SUMMARY="$SUMMARY\n  Math Standard Library"; fi
if [ "$INSTALL_DOC" = true ]; then SUMMARY="$SUMMARY\n  Offline Documentation"; fi
SUMMARY="$SUMMARY\n\nAdditional tasks:"
if [ "$INSTALL_MIME" = true ]; then
    SUMMARY="$SUMMARY\n  Register file associations and icons"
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
mkdir -p "$USER_BIN_DIR"

cp "$SCRIPT_DIR/xcx" "$INSTALL_BIN_DIR/"
chmod +x "$INSTALL_BIN_DIR/xcx"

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
    cp -r "$SCRIPT_DIR/resources/icons" "$INSTALL_DIR/" 2>/dev/null || true
fi

ln -sf "$INSTALL_BIN_DIR/xcx" "$USER_BIN_DIR/xcx"

add_path_entry() {
    local profile="$1" line existing
    line='case ":$PATH:" in *":$HOME/.local/bin:"*) ;; *) export PATH="$HOME/.local/bin:$PATH" ;; esac'
    if [ -f "$profile" ]; then
        while IFS= read -r existing || [ -n "$existing" ]; do
            if [ "$existing" = "$line" ]; then return; fi
        done < "$profile"
    fi
    printf '\n%s\n' "$line" >> "$profile"
}

case "${SHELL##*/}" in
    zsh)
        SHELL_CONFIG_DIR="${ZDOTDIR:-$HOME}"
        mkdir -p "$SHELL_CONFIG_DIR"
        add_path_entry "$SHELL_CONFIG_DIR/.zprofile"
        add_path_entry "$SHELL_CONFIG_DIR/.zshrc"
        ;;
    bash|"")
        LOGIN_PROFILE="$HOME/.profile"
        if [ -f "$HOME/.bash_profile" ]; then
            LOGIN_PROFILE="$HOME/.bash_profile"
        elif [ -f "$HOME/.bash_login" ]; then
            LOGIN_PROFILE="$HOME/.bash_login"
        fi
        add_path_entry "$LOGIN_PROFILE"
        add_path_entry "$HOME/.bashrc"
        ;;
    *)
        add_path_entry "$HOME/.profile"
        printf 'For shells that do not read ~/.profile, add ~/.local/bin to their PATH configuration.\n'
        ;;
esac

if [ "$INSTALL_MIME" = true ]; then
    MIME_DIR="$HOME/.local/share/mime/packages"
    mkdir -p "$MIME_DIR"

    cat > "$MIME_DIR/application-x-xcx.xml" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-xcx">
    <comment>XCX Script File</comment>
    <glob pattern="*.xcx"/>
    <icon name="application-x-xcx"/>
  </mime-type>
</mime-info>
EOF

    if command -v update-mime-database &> /dev/null; then
        update-mime-database "$HOME/.local/share/mime"
    fi

    ICON_DIR="$HOME/.local/share/icons/hicolor/256x256/mimetypes"
    mkdir -p "$ICON_DIR"

    if [ -f "$INSTALL_DIR/icons/xcx.ico" ]; then
        cp "$INSTALL_DIR/icons/xcx.ico" "$ICON_DIR/application-x-xcx.ico"
    fi

    if command -v gtk-update-icon-cache &> /dev/null; then
        gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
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
rm -f "$USER_BIN_DIR/xcx"

rm -f "$HOME/.local/share/mime/packages/application-x-xcx.xml"
if [ -d "$HOME/.local/share/mime" ] && command -v update-mime-database &> /dev/null; then
    update-mime-database "$HOME/.local/share/mime"
fi

rm -f "$HOME/.local/share/icons/hicolor/256x256/mimetypes/application-x-xcx.ico"
if command -v gtk-update-icon-cache &> /dev/null; then
    gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" 2>/dev/null || true
fi

printf 'XCX Compiler Ecosystem was successfully removed from your computer.\\n'
EOF
chmod +x "$INSTALL_DIR/uninstall.sh"

printf '\nXCX installation complete.\nInstalled to: %s\nExecutable linked in: %s\nOpen a new terminal to use the updated PATH.\nFor this terminal, run:\n  export PATH="$HOME/.local/bin:$PATH"\n' "$INSTALL_DIR" "$USER_BIN_DIR"
