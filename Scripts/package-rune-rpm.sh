#!/usr/bin/env bash
# Build the release binary and package an .rpm for Fedora, RHEL-compatible, and openSUSE systems.
set -euo pipefail

repo=$(cd -- "$(dirname -- "$0")/.." && pwd)
output=${1:-"$repo/build/linux"}
manifest="$repo/core/flotilla-rune-mvp/Cargo.toml"
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$manifest")
raw_arch=${2:-$(uname -m)}
case "$raw_arch" in
  arm64|aarch64) rpm_arch=aarch64; stage_arch=arm64 ;;
  amd64|x86_64) rpm_arch=x86_64; stage_arch=amd64 ;;
  *) echo "Unsupported RPM architecture: $raw_arch" >&2; exit 2 ;;
esac

work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
stage="$work/stage"
topdir="$work/rpmbuild"
mkdir -p "$stage" "$topdir"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}

"$repo/Scripts/package-rune-stage.sh" "$stage" usr "$stage_arch"

# Disable automatic dependency discovery when cross-packaging on Debian/Ubuntu,
# because Electron's bundled shared libraries (libffmpeg, libEGL, etc.) reference
# private SONAMEs inside runtime/ that RPM does not resolve from system repos.
cat > "$topdir/SPECS/flotilla-rune.spec" <<SPEC
%global _build_id_links none
%global __os_install_post %{nil}
%undefine _missing_build_ids_terminate_build

Name:           flotilla-rune
Version:        $version
Release:        1
Summary:        Desktop workspace for local coding agents
License:        MIT
AutoReqProv:    no
Requires:       git >= 2.43
Requires:       tmux >= 3.4
Requires:       /usr/bin/gio

%description
Run and observe coding-agent sessions and their Git worktrees on Linux.

%install
rm -rf %{buildroot}
mkdir -p %{buildroot}
cp -a "$stage"/. %{buildroot}/

%files
%defattr(-, root, root, -)
/usr/bin/flotilla-rune
/usr/lib/flotilla-rune
/usr/share/doc/flotilla-rune
/usr/share/applications/flotilla-rune.desktop
/usr/share/icons/hicolor/*/apps/flotilla-rune.png
SPEC

rpmbuild -bb \
  --define "_topdir $topdir" \
  --target "$rpm_arch-linux" \
  "$topdir/SPECS/flotilla-rune.spec"

mkdir -p "$output"
rpm_file="$topdir/RPMS/$rpm_arch/flotilla-rune-${version}-1.${rpm_arch}.rpm"
install -m644 "$rpm_file" "$output/flotilla-rune-${version}-1.${rpm_arch}.rpm"
