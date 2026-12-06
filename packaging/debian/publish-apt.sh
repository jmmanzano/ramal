#!/usr/bin/env bash
set -euo pipefail

repo=$(realpath "$1")
package=$(realpath "$2")
: "${APT_GPG_PRIVATE_KEY:?Missing APT_GPG_PRIVATE_KEY}"
: "${APT_GPG_FINGERPRINT:?Missing APT_GPG_FINGERPRINT}"
[[ $(dpkg-deb -f "$package" Package) == ramal ]]
[[ $(dpkg-deb -f "$package" Architecture) == amd64 ]]

export GNUPGHOME
GNUPGHOME=$(mktemp -d)
chmod 700 "$GNUPGHOME"
trap 'rm -rf "$GNUPGHOME"' EXIT
printf '%s\n' "$APT_GPG_PRIVATE_KEY" | gpg --batch --import
gpg --batch --list-secret-keys "$APT_GPG_FINGERPRINT" >/dev/null
gpg --batch --export "$APT_GPG_FINGERPRINT" > "$GNUPGHOME/public.gpg"
[[ -s "$GNUPGHOME/public.gpg" ]]
if [[ ! -s "$repo/key.gpg" ]] || ! cmp -s "$repo/key.gpg" "$GNUPGHOME/public.gpg"; then
  echo 'Signing key differs from the published key' >&2
  exit 1
fi

version=$(dpkg-deb -f "$package" Version)
[[ "$version" =~ ^[0-9A-Za-z.+:~_-]+$ ]]
mkdir -p "$repo/pool/main" "$repo/dists/stable/main/binary-amd64"
destination="$repo/pool/main/ramal_${version}_amd64.deb"
if [[ -e "$destination" ]] && ! cmp -s "$package" "$destination"; then
  echo 'Refusing to replace an existing package with different contents' >&2
  exit 1
fi
cp "$package" "$destination"
cd "$repo"
apt-ftparchive packages pool/main > dists/stable/main/binary-amd64/Packages
gzip -n -9 -c dists/stable/main/binary-amd64/Packages > dists/stable/main/binary-amd64/Packages.gz
apt-ftparchive -o APT::FTPArchive::Release::Origin=Alquife \
  -o APT::FTPArchive::Release::Label=Alquife \
  -o APT::FTPArchive::Release::Suite=stable \
  -o APT::FTPArchive::Release::Codename=stable \
  -o APT::FTPArchive::Release::Architectures=amd64 \
  -o APT::FTPArchive::Release::Components=main \
  release dists/stable > dists/stable/Release
gpg --batch --yes --pinentry-mode loopback --passphrase "${APT_GPG_PASSPHRASE:-}" \
  --local-user "$APT_GPG_FINGERPRINT" --clearsign \
  --output dists/stable/InRelease dists/stable/Release
gpg --batch --yes --pinentry-mode loopback --passphrase "${APT_GPG_PASSPHRASE:-}" \
  --local-user "$APT_GPG_FINGERPRINT" --armor --detach-sign \
  --output dists/stable/Release.gpg dists/stable/Release
