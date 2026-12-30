#!/usr/bin/env bash
# Publica un .deb de Ramal en un repositorio APT firmado.
# Uso: publish-apt.sh <repo-apt> <carpeta-debs> <stable|unstable>
#
# Las versiones estables van a pool/main, que comparte el repositorio con otros
# paquetes; el índice stable se genera desde ese pool para no perderlos.
# Las candidatas (rc) van a pool/unstable, para que nunca lleguen al índice stable.
set -euo pipefail

repo=$(realpath "$1")
debs=$(realpath "$2")
distribution="$3"
: "${APT_GPG_PRIVATE_KEY:?Missing APT_GPG_PRIVATE_KEY}"
: "${APT_GPG_FINGERPRINT:?Missing APT_GPG_FINGERPRINT}"

#  apt rechaza cambios de Origin o Label en un repositorio ya conocido. La suite
#  stable es compartida con Alquife, así que conserva sus mismos valores.
case "$distribution" in
  stable) pool="pool/main"; origin=Alquife ;;
  unstable) pool="pool/unstable"; origin=Ramal ;;
  *) echo "Distribution must be stable or unstable" >&2; exit 1 ;;
esac

export GNUPGHOME
GNUPGHOME=$(mktemp -d)
chmod 700 "$GNUPGHOME"
trap 'rm -rf "$GNUPGHOME"' EXIT
printf '%s\n' "$APT_GPG_PRIVATE_KEY" | gpg --batch --import
gpg --batch --list-secret-keys "$APT_GPG_FINGERPRINT" >/dev/null

mkdir -p "$repo/$pool" "$repo/dists/$distribution/main/binary-amd64"
shopt -s nullglob
packages=("$debs"/*.deb)
[[ ${#packages[@]} -eq 1 ]] || { echo "Expected exactly one deb" >&2; exit 1; }
[[ $(dpkg-deb -f "${packages[0]}" Package) == ramal ]]
[[ $(dpkg-deb -f "${packages[0]}" Architecture) == amd64 ]]
destination="$repo/$pool/$(basename "${packages[0]}")"
if [[ -e "$destination" ]] && ! cmp -s "${packages[0]}" "$destination"; then
  echo "Refusing to replace an existing package with different contents" >&2
  exit 1
fi
cp "${packages[0]}" "$destination"
touch "$repo/.nojekyll"
gpg --batch --export "$APT_GPG_FINGERPRINT" > "$GNUPGHOME/public.gpg"
[[ -s "$GNUPGHOME/public.gpg" ]]
if [[ -s "$repo/key.gpg" ]] && ! cmp -s "$repo/key.gpg" "$GNUPGHOME/public.gpg"; then
  echo "Signing key differs from the published key; rotate it deliberately" >&2
  exit 1
fi
cp "$GNUPGHOME/public.gpg" "$repo/key.gpg"
cd "$repo"
apt-ftparchive packages "$pool" > "dists/$distribution/main/binary-amd64/Packages"
gzip -n -9 -c "dists/$distribution/main/binary-amd64/Packages" > "dists/$distribution/main/binary-amd64/Packages.gz"
apt-ftparchive -o "APT::FTPArchive::Release::Origin=$origin" \
  -o "APT::FTPArchive::Release::Label=$origin" \
  -o "APT::FTPArchive::Release::Suite=$distribution" \
  -o "APT::FTPArchive::Release::Codename=$distribution" \
  -o APT::FTPArchive::Release::Architectures=amd64 \
  -o APT::FTPArchive::Release::Components=main \
  release "dists/$distribution" > "dists/$distribution/Release"
gpg --batch --yes --pinentry-mode loopback --passphrase "${APT_GPG_PASSPHRASE:-}" \
  --local-user "$APT_GPG_FINGERPRINT" --clearsign \
  --output "dists/$distribution/InRelease" "dists/$distribution/Release"
gpg --batch --yes --pinentry-mode loopback --passphrase "${APT_GPG_PASSPHRASE:-}" \
  --local-user "$APT_GPG_FINGERPRINT" --armor --detach-sign \
  --output "dists/$distribution/Release.gpg" "dists/$distribution/Release"
