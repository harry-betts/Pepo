#!/bin/sh
# Installs Pepo, or updates it if it is already installed.
#
#   curl -fsSL https://raw.githubusercontent.com/hdbz1/Pepo/main/install.sh | sh
#
# Run the same command again later to update. Options (after `sh -s --` when piping):
#   --dir DIR       where to put the `pepo` program (default: ~/.local/bin, or $PEPO_INSTALL_DIR)
#   --version TAG   install this release instead of the newest one, for example v0.2.3
#   --help          show this text
#
# Only the `pepo` program and a small version file next to it are written.
# Your worlds and settings are never touched.

set -eu

REPO="hdbz1/Pepo"

say() { printf '%s\n' "$*"; }
fail() { printf 'install.sh: %s\n' "$*" >&2; exit 1; }
have() { command -v "$1" >/dev/null 2>&1; }

usage() {
    cat <<'EOF'
Installs Pepo, or updates it if it is already installed.

Options:
  --dir DIR       where to put the pepo program (default: ~/.local/bin, or $PEPO_INSTALL_DIR)
  --version TAG   install this release instead of the newest one, for example v0.2.3
  --help          show this text

Only the pepo program and a small version file next to it are written.
Your worlds and settings are never touched.
EOF
}

# fetch URL FILE
fetch() {
    if have curl; then
        curl -fsSL --retry 3 -o "$2" "$1"
    else
        wget -q -O "$2" "$1"
    fi
}

# The newest release tag, read from where GitHub's "latest" page redirects to.
latest_tag() {
    url="https://github.com/$REPO/releases/latest"
    if have curl; then
        final=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$url")
    else
        final=$(wget -q -S --spider "$url" 2>&1 | grep -i '^ *location: ' | tail -n 1 | sed 's/^[^:]*: *//' | tr -d '\r')
    fi
    case "$final" in
        */releases/tag/*) say "${final##*/}" ;;
        *) return 1 ;;
    esac
}

# sha256 of a file, or nothing if this system has no tool for it.
sha256_of() {
    if have sha256sum; then
        sha256sum "$1" | cut -d ' ' -f 1
    elif have shasum; then
        shasum -a 256 "$1" | cut -d ' ' -f 1
    fi
}

main() {
    dir="${PEPO_INSTALL_DIR:-$HOME/.local/bin}"
    tag=""
    while [ $# -gt 0 ]; do
        case "$1" in
            --dir) [ $# -ge 2 ] || fail "--dir needs a folder"; dir="$2"; shift 2 ;;
            --dir=*) dir="${1#--dir=}"; shift ;;
            --version) [ $# -ge 2 ] || fail "--version needs a tag such as v0.2.3"; tag="$2"; shift 2 ;;
            --version=*) tag="${1#--version=}"; shift ;;
            -h|--help) usage; exit 0 ;;
            *) fail "unknown option: $1 (try --help)" ;;
        esac
    done

    have curl || have wget || fail "curl or wget is needed"
    have tar || fail "tar is needed"

    os=$(uname -s)
    arch=$(uname -m)
    case "$os/$arch" in
        Linux/x86_64|Linux/amd64) asset="pepo-linux-x86_64" ;;
        Linux/aarch64|Linux/arm64) asset="pepo-linux-arm64" ;;
        Darwin/arm64) asset="pepo-macos-arm64" ;;
        Darwin/x86_64) fail "there is no build for Intel Macs; build from source instead (see the README)" ;;
        *) fail "there is no build for $os $arch; build from source instead (see the README)" ;;
    esac

    if [ -z "$tag" ]; then
        tag=$(latest_tag) || fail "could not find the newest release; check your connection, or pass --version"
    fi
    case "$tag" in
        v*) ;;
        *) tag="v$tag" ;;
    esac

    marker="$dir/.pepo-version"
    installed=""
    if [ -f "$marker" ] && [ -x "$dir/pepo" ]; then
        installed=$(cat "$marker")
    fi
    if [ "$installed" = "$tag" ]; then
        say "Pepo $tag is already installed in $dir. Nothing to do."
        exit 0
    fi

    mkdir -p "$dir"
    # Work next to the target so the final move is a rename: that is safe even while a server is running.
    tmp=$(mktemp -d "$dir/.pepo-install.XXXXXX")
    trap 'rm -rf "$tmp"' EXIT
    trap 'exit 1' INT TERM HUP

    base="https://github.com/$REPO/releases/download/$tag"
    say "Downloading Pepo $tag ($asset)..."
    fetch "$base/$asset.tar.gz" "$tmp/$asset.tar.gz" \
        || fail "download failed: $base/$asset.tar.gz"

    if fetch "$base/SHA256SUMS" "$tmp/SHA256SUMS" 2>/dev/null; then
        want=$(awk -v f="$asset.tar.gz" '$2 == f || $2 == "*" f { print $1 }' "$tmp/SHA256SUMS")
        got=$(sha256_of "$tmp/$asset.tar.gz")
        if [ -z "$want" ]; then
            fail "the release's checksum list has no entry for $asset.tar.gz"
        elif [ -z "$got" ]; then
            fail "no sha256 tool found (sha256sum or shasum), so the download cannot be checked"
        elif [ "$want" != "$got" ]; then
            fail "the download does not match its checksum; try again"
        fi
    else
        fail "could not get this release's checksum list, so the download cannot be checked; try again"
    fi

    tar -xzf "$tmp/$asset.tar.gz" -C "$tmp"
    [ -f "$tmp/$asset/pepo" ] || fail "the download did not contain the pepo program"
    chmod +x "$tmp/$asset/pepo"
    mv -f "$tmp/$asset/pepo" "$dir/pepo"
    printf '%s\n' "$tag" > "$marker"

    if [ -n "$installed" ]; then
        say "Updated Pepo from $installed to $tag in $dir."
        say "Restart any running server to use the new version."
    else
        say "Installed Pepo $tag to $dir/pepo."
        say ""
        say "To start a server, make a folder for it and run pepo there:"
        say "    mkdir -p ~/my-server && cd ~/my-server && pepo"
        say "Run this installer again at any time to update."
    fi

    case ":$PATH:" in
        *":$dir:"*) ;;
        *)
            say ""
            say "Note: $dir is not on your PATH. Start Pepo with its full path ($dir/pepo),"
            say "or add this line to your shell profile:"
            say "    export PATH=\"$dir:\$PATH\""
            ;;
    esac
}

main "$@"
