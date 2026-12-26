#!/usr/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Makes the key that signs the Android app, once, on the computer of the person who keeps it: apps/android/make_key.sh FILE
# Asks for a new password. Works with the openssl of a Mac too. Keep FILE and the password in two safe places: without
# them nobody can ever update an installed app.
set -euo pipefail

file=${1:?is where to write the keystore, outside of the repository}
[ ! -e "$file" ] || { echo "$file is there already" >&2; exit 1; }
if [ -z "${ANDROID_KEYS_PASSWORD:-}" ]; then
  read -rsp "New password, at least 12 characters: " ANDROID_KEYS_PASSWORD && echo >&2
  read -rsp "Once more: " again && echo >&2
  [ "$ANDROID_KEYS_PASSWORD" = "$again" ] || { echo "They differ" >&2; exit 1; }
fi
[ "${#ANDROID_KEYS_PASSWORD}" -ge 12 ] || { echo "Too short" >&2; exit 1; }
export ANDROID_KEYS_PASSWORD

umask 077
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Google asks for a key that is valid until after 2033.
openssl req -x509 -newkey rsa:4096 -sha256 -days 18250 -subj "/CN=Perfect SDR" -keyout "$work/key.pem" -out "$work/cert.pem" \
  -passout env:ANDROID_KEYS_PASSWORD
openssl pkcs12 -export -name release -inkey "$work/key.pem" -in "$work/cert.pem" -passin env:ANDROID_KEYS_PASSWORD \
  -passout env:ANDROID_KEYS_PASSWORD -out "$file"
echo "The fingerprint, which is no secret:"
openssl x509 -in "$work/cert.pem" -noout -fingerprint -sha256
