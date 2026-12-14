XCX 5.0a — Runtime & Compiler (Linux)

XCX is a backend programming language with a built-in runtime.
This package contains the compiler and basic tooling for Linux.

Choose the archive matching your processor: amd64 for Intel/AMD x86-64,
arm64 for AArch64. Both use the same installation steps below.

--------------------------------------------------

INSTALLATION

The installer uses Bash and standard system utilities; no additional dialog
packages are required. Answer the terminal prompts with y or n, press Enter
to accept the displayed default, or enter q to cancel before installation.

1. Open Terminal.
2. Navigate to the extracted folder.
3. Run the installer:

   ./install.sh

4. Open a new terminal, then verify installation:

   xcx --version

The installer adds ~/.local/bin to Bash login/interactive startup files or
Zsh .zprofile/.zshrc (respecting ZDOTDIR), without duplicate entries on reinstall.
Other shells receive a ~/.profile entry and may need shell-specific setup.
To use XCX immediately in the current terminal, run:

   export PATH="$HOME/.local/bin:$PATH"

The uninstaller retains this shared user-bin PATH entry and your shell files.

--------------------------------------------------

UNINSTALLATION

To uninstall XCX:
1. Run the generated uninstaller script:

   ~/.local/share/xcx/uninstall.sh

--------------------------------------------------

USAGE

Run a file:

   xcx file.xcx

Start interactive mode (REPL):

   xcx

Example:

   >! "Hello, world!";

--------------------------------------------------

WHAT IS INCLUDED

- xcx               → compiler + runtime
- PAX               → package manager (preview)
- Offline docs      → language reference & compiler specifications

--------------------------------------------------

PROJECT STATUS

XCX 5.0a is the current release; XCX 5.0b is under active development.

- Suitable for: small tools, experiments, learning
- Not suitable for: production systems

APIs and behavior may change between versions.

--------------------------------------------------

KNOWN NOTES

- Supported platform: Linux (x86_64 / AArch64)
- Native ARM64 release qualification depends on the matching CI test run.
- PAX binary self-upgrade is not architecture-aware on Linux; do not use
  xcx pax upgrade xcx or xcx pax upgrade all on ARM64 until this is implemented.
- Note: This release has been tested on Ubuntu and Arch Linux.
- JIT optimizations apply mainly to loops
- Some features (fibers, database) have known limitations

--------------------------------------------------

DOCUMENTATION

Online:
https://xcxlang.com/docs

--------------------------------------------------

SUPPORT

Issues and bugs:
https://github.com/xcx-lang/xcx-compiler/issues

--------------------------------------------------

XCX is a personal project focused on runtime design and language architecture.
