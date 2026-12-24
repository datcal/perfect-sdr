#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Installs the Linux packages on systems people use and starts them. For the release workflow, not for a computer at home.
# Usage: packaging/try-linux.sh FOLDER, which has one package of each kind. Pictures of the windows go to FOLDER/pictures.
# Needs docker, flatpak, xvfb, imagemagick, a software Vulkan driver, and access to Docker Hub and Flathub.
set -euo pipefail
cd "$1"
folder=$PWD
mkdir -p pictures

echo "::group::.deb on Debian 12"
docker run --rm -v "$folder:/try:ro" debian:12 sh -ec '
  apt-get update -qq
  apt-get install -y -qq --no-install-recommends /try/*.deb > /dev/null
  perfect-sdr --help'
echo "::endgroup::"

echo "::group::.rpm on Fedora"
docker run --rm -v "$folder:/try:ro" fedora:latest sh -ec '
  dnf install -y -q --setopt=install_weak_deps=False /try/*.rpm
  perfect-sdr --help'
echo "::endgroup::"

# Opens the window on a screen that nobody sees, and fails if the app does not stay open. With a name for the picture.
open_window() {
  local picture=$folder/pictures/$1.png
  shift
  # shellcheck disable=SC2016
  xvfb-run -a -s "-screen 0 1440x900x24" bash -c '
    picture=$1; shift
    "$@" --mute & app=$!
    sleep 20
    import -window root "$picture"
    kill -0 $app
    kill $app' - "$picture" "$@"
}

echo "::group::AppImage"
chmod +x ./*.AppImage
APPIMAGE_EXTRACT_AND_RUN=1 open_window appimage ./*.AppImage
echo "::endgroup::"

echo "::group::Flatpak"
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak install --user --noninteractive ./*.flatpak
open_window flatpak dbus-run-session flatpak run --user io.github.datcal.perfect-sdr
echo "::endgroup::"
