#!/usr/bin/env bash
set -euo pipefail

BINARY_NAME="maven-runtime"
CARGO_BIN_NAME="runtime"

# ── Colors ──────────────────────────────────────────────────────────
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[0;33m'
CYAN='\033[0;36m'
BOLD='\033[1m'
DIM='\033[2m'
RESET='\033[0m'

info()  { printf "${CYAN}${BOLD}=>${RESET} %s\n" "$1"; }
ok()    { printf "${GREEN}${BOLD} ✓${RESET} %s\n" "$1"; }
warn()  { printf "${YELLOW}${BOLD} !${RESET} %s\n" "$1"; }
fail()  { printf "${RED}${BOLD} ✗${RESET} %s\n" "$1" >&2; exit 1; }

# ── Detect OS and architecture ──────────────────────────────────────
detect_platform() {
    OS="$(uname -s)"
    ARCH="$(uname -m)"

    case "$OS" in
        Darwin)
            PLATFORM="macos"
            INSTALL_DIR="/usr/local/bin"
            ;;
        Linux)
            PLATFORM="linux"
            # Detect distro family
            if [ -f /etc/os-release ]; then
                . /etc/os-release
                DISTRO_ID="${ID:-unknown}"
                DISTRO_FAMILY="${ID_LIKE:-$DISTRO_ID}"
            elif [ -f /etc/redhat-release ]; then
                DISTRO_ID="rhel"
                DISTRO_FAMILY="rhel"
            else
                DISTRO_ID="unknown"
                DISTRO_FAMILY="unknown"
            fi
            INSTALL_DIR="/usr/local/bin"
            ;;
        *)
            fail "Unsupported OS: $OS"
            ;;
    esac

    ok "Platform: ${PLATFORM} (${ARCH})"
    if [ "$PLATFORM" = "linux" ]; then
        ok "Distro: ${DISTRO_ID} (family: ${DISTRO_FAMILY})"
    fi
}

# ── Check / install dependencies ────────────────────────────────────
check_rust() {
    if command -v rustc &>/dev/null && command -v cargo &>/dev/null; then
        RUST_VERSION="$(rustc --version | awk '{print $2}')"
        ok "Rust ${RUST_VERSION} found"
        return 0
    fi
    return 1
}

install_rust() {
    warn "Rust not found. Installing via rustup..."
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
    source "${HOME}/.cargo/env"
    check_rust || fail "Rust installation failed"
}

install_system_deps() {
    if [ "$PLATFORM" = "macos" ]; then
        # macOS: Xcode CLT provides everything needed
        if ! xcode-select -p &>/dev/null; then
            info "Installing Xcode Command Line Tools..."
            xcode-select --install
            warn "Re-run this script after Xcode CLT finishes installing"
            exit 0
        fi
        ok "Xcode CLT found"

    elif [ "$PLATFORM" = "linux" ]; then
        info "Checking system build dependencies..."

        # Determine package manager and required packages
        if command -v apt-get &>/dev/null; then
            PKG_MGR="apt-get"
            PACKAGES="build-essential pkg-config libssl-dev"
        elif command -v dnf &>/dev/null; then
            PKG_MGR="dnf"
            PACKAGES="gcc gcc-c++ make pkg-config openssl-devel"
        elif command -v yum &>/dev/null; then
            PKG_MGR="yum"
            PACKAGES="gcc gcc-c++ make pkg-config openssl-devel"
        elif command -v pacman &>/dev/null; then
            PKG_MGR="pacman"
            PACKAGES="base-devel openssl pkg-config"
        elif command -v apk &>/dev/null; then
            PKG_MGR="apk"
            PACKAGES="build-base openssl-dev pkgconf"
        elif command -v zypper &>/dev/null; then
            PKG_MGR="zypper"
            PACKAGES="gcc gcc-c++ make pkg-config libopenssl-devel"
        else
            warn "Could not detect package manager. Ensure you have: C compiler, pkg-config, OpenSSL dev headers"
            return 0
        fi

        # Check if we can skip install (test for cc and pkg-config)
        if command -v cc &>/dev/null && command -v pkg-config &>/dev/null; then
            ok "Build dependencies found"
            return 0
        fi

        info "Installing: ${PACKAGES} (via ${PKG_MGR})"
        case "$PKG_MGR" in
            apt-get)  sudo apt-get update -qq && sudo apt-get install -y -qq $PACKAGES ;;
            dnf)      sudo dnf install -y -q $PACKAGES ;;
            yum)      sudo yum install -y -q $PACKAGES ;;
            pacman)   sudo pacman -Sy --noconfirm --needed $PACKAGES ;;
            apk)      sudo apk add --quiet $PACKAGES ;;
            zypper)   sudo zypper install -y $PACKAGES ;;
        esac
        ok "System dependencies installed"
    fi
}

# ── Build ───────────────────────────────────────────────────────────
build_binary() {
    SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    info "Building release binary..."
    (cd "$SCRIPT_DIR" && cargo build --release --quiet)
    BUILT_BINARY="${SCRIPT_DIR}/target/release/${CARGO_BIN_NAME}"

    if [ ! -f "$BUILT_BINARY" ]; then
        fail "Build succeeded but binary not found at ${BUILT_BINARY}"
    fi

    ok "Built: ${BUILT_BINARY}"
}

# ── Install ─────────────────────────────────────────────────────────
install_binary() {
    info "Installing ${BINARY_NAME} to ${INSTALL_DIR}..."

    # Ensure install directory exists
    if [ ! -d "$INSTALL_DIR" ]; then
        sudo mkdir -p "$INSTALL_DIR"
    fi

    DEST="${INSTALL_DIR}/${BINARY_NAME}"

    # Copy binary (use sudo if needed)
    if [ -w "$INSTALL_DIR" ]; then
        cp "$BUILT_BINARY" "$DEST"
        chmod +x "$DEST"
    else
        sudo cp "$BUILT_BINARY" "$DEST"
        sudo chmod +x "$DEST"
    fi

    ok "Installed: ${DEST}"

    # Verify it's on PATH
    if command -v "$BINARY_NAME" &>/dev/null; then
        ok "${BINARY_NAME} is on PATH"
    else
        warn "${INSTALL_DIR} is not on your PATH. Add it:"
        echo "  export PATH=\"${INSTALL_DIR}:\$PATH\""
    fi
}

# ── Install runtime files to ~/.maven-runtime/ ────────────────────
RUNTIME_DATA_DIR="${HOME}/.maven-runtime"

install_runtime_files() {
    SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    info "Installing runtime files to ${RUNTIME_DATA_DIR}..."

    mkdir -p "$RUNTIME_DATA_DIR"

    # Copy prompts/ (system prompt, skills, context templates)
    if [ -d "${SCRIPT_DIR}/prompts" ]; then
        cp -R "${SCRIPT_DIR}/prompts" "${RUNTIME_DATA_DIR}/"
        ok "Copied prompts/"
    else
        warn "No prompts/ directory found in source"
    fi

    # Copy memory/ directory structure (schemas, trajectories, learned)
    if [ -d "${SCRIPT_DIR}/memory" ]; then
        cp -R "${SCRIPT_DIR}/memory" "${RUNTIME_DATA_DIR}/"
        ok "Copied memory/"
    else
        # Create empty directory structure
        mkdir -p "${RUNTIME_DATA_DIR}/memory/schemas"
        mkdir -p "${RUNTIME_DATA_DIR}/memory/trajectories"
        mkdir -p "${RUNTIME_DATA_DIR}/memory/learned"
        ok "Created empty memory/ structure"
    fi

    # Ensure empty subdirectories exist even if source had none
    mkdir -p "${RUNTIME_DATA_DIR}/memory/schemas"
    mkdir -p "${RUNTIME_DATA_DIR}/memory/trajectories"
    mkdir -p "${RUNTIME_DATA_DIR}/memory/learned"

    # Copy .env if it exists in source, otherwise copy from config example
    if [ -f "${SCRIPT_DIR}/.env" ]; then
        cp "${SCRIPT_DIR}/.env" "${RUNTIME_DATA_DIR}/.env"
        ok "Copied .env"
    elif [ -f "${SCRIPT_DIR}/../config/.env.example" ]; then
        cp "${SCRIPT_DIR}/../config/.env.example" "${RUNTIME_DATA_DIR}/.env"
        warn "Copied .env.example → Edit ${RUNTIME_DATA_DIR}/.env with your API keys"
    else
        warn "No .env found. Create ${RUNTIME_DATA_DIR}/.env with at least:"
        echo "  OPENROUTER_API_KEY=your-key"
        echo "  DEFAULT_MODEL=your-model-id"
    fi

    ok "Runtime files installed to ${RUNTIME_DATA_DIR}"
}

# ── Main ────────────────────────────────────────────────────────────
main() {
    printf "\n${BOLD}${CYAN}Maven Runtime${RESET} ${DIM}installer${RESET}\n\n"

    detect_platform
    install_system_deps
    check_rust || install_rust
    build_binary
    install_binary
    install_runtime_files

    printf "\n${GREEN}${BOLD}Done!${RESET} Run ${CYAN}${BINARY_NAME}${RESET} from any directory.\n\n"
}

main "$@"
