#!/bin/sh
# 0.40.1: builds the signed Flatpak repository that GitHub Pages serves (workflow flatpak-repo.yml).
#
#   flatpak_repo.sh BUNDLES OUT URL VERSION
#
# BUNDLES  directory with the release's deplex-desktop-<version>-<arch>.flatpak files
# OUT      empty directory; becomes the Pages site (repo/, deplex.flatpakrepo, the .flatpakref, index.html)
# URL      the site's address with a trailing slash, e.g. https://nrahkko.github.io/deplex/
# VERSION  release version without the v, shown on the page
#
# Environment: GPG_HOMEDIR (gnupg directory holding the signing key) and GPG_KEY_ID (its fingerprint).
# The public key is desktop/flatpak/deplex-flatpak.gpg; the script refuses a key that does not match it, so a
# wrong secret never signs a published repository.
#
# The repository holds only the newest version: clients fetch the changed objects by content, so no history is
# needed, and the site stays a few megabytes. Each commit is imported from the release bundle unchanged (same
# checksum as an installed bundle) and given a detached signature; the summary is signed too.
set -eu

BUNDLES=$1 OUT=$2 URL=$3 VERSION=$4
APP=io.github.nrahkko.deplex.desktop
JUURI=$(cd "$(dirname "$0")/../.." && pwd)
JULKINEN="$JUURI/desktop/flatpak/deplex-flatpak.gpg"
: "${GPG_HOMEDIR:?}" "${GPG_KEY_ID:?}"

case "$URL" in */) ;; *) echo "URL must end with /" >&2; exit 2 ;; esac

# The signing key must be the one whose public half is in the source tree.
ODOTUS=$(gpg --batch --with-colons --show-keys "$JULKINEN" 2>/dev/null | awk -F: '/^fpr/{print $10; exit}')
[ "$ODOTUS" = "$GPG_KEY_ID" ] || { echo "signing key $GPG_KEY_ID is not desktop/flatpak/deplex-flatpak.gpg ($ODOTUS)" >&2; exit 1; }
gpg --homedir "$GPG_HOMEDIR" --batch --list-secret-keys "$GPG_KEY_ID" >/dev/null

mkdir -p "$OUT"
[ -z "$(ls -A "$OUT")" ] || { echo "$OUT is not empty" >&2; exit 2; }
REPO="$OUT/repo"
ostree init --mode=archive-z2 --repo="$REPO"

N=0
for b in "$BUNDLES"/deplex-desktop-*.flatpak; do
    [ -e "$b" ] || continue
    flatpak build-import-bundle "$REPO" "$b"
    N=$((N + 1))
done
[ "$N" -gt 0 ] || { echo "no bundles in $BUNDLES" >&2; exit 1; }

# Bundles from 0.40.1 on are signed in CI already; older ones (0.40.0) get the signature here.
TARK=$(mktemp -d)
cp "$JULKINEN" "$TARK/pubring.gpg"
allekirjoitettu() {
    ostree show --repo="$REPO" --gpg-homedir="$TARK" "$1" 2>/dev/null | grep -q 'Good signature from "Deplex Flatpak repository'
}
for r in $(ostree refs --repo="$REPO" | grep "^app/$APP/"); do
    allekirjoitettu "$r" && continue
    A=$(echo "$r" | cut -d/ -f3)
    flatpak build-sign --arch="$A" --gpg-sign="$GPG_KEY_ID" --gpg-homedir="$GPG_HOMEDIR" "$REPO" "$APP" master
done

flatpak build-update-repo --gpg-sign="$GPG_KEY_ID" --gpg-homedir="$GPG_HOMEDIR" \
    --title="Deplex" --comment="Deplex desktop app" --homepage="https://github.com/nrahkko/deplex" \
    --default-branch=master --generate-static-deltas --prune "$REPO"

# Every ref must verify against the public key alone (as a client would check it).
for r in $(ostree refs --repo="$REPO" | grep "^app/$APP/"); do
    allekirjoitettu "$r" || { echo "$r is not signed by the repository key" >&2; exit 1; }
done
rm -rf "$TARK"

AVAIN=$(base64 -w0 "$JULKINEN")
cat > "$OUT/deplex.flatpakrepo" <<EOF
[Flatpak Repo]
Title=Deplex
Url=${URL}repo/
Homepage=https://github.com/nrahkko/deplex
Comment=Deplex desktop app
Description=Updates for the Deplex desktop app
Icon=${URL}deplex.png
GPGKey=$AVAIN
EOF
cat > "$OUT/$APP.flatpakref" <<EOF
[Flatpak Ref]
Name=$APP
Branch=master
Title=Deplex
Url=${URL}repo/
SuggestRemoteName=deplex
RuntimeRepo=https://dl.flathub.org/repo/flathub.flatpakrepo
IsRuntime=false
Homepage=https://github.com/nrahkko/deplex
Icon=${URL}deplex.png
GPGKey=$AVAIN
EOF
cp "$JUURI/desktop/icons/128x128.png" "$OUT/deplex.png"
cp "$JULKINEN" "$OUT/deplex-flatpak.gpg"
touch "$OUT/.nojekyll"

cat > "$OUT/index.html" <<EOF
<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Deplex Flatpak repository</title>
<style>body{font:16px/1.5 system-ui,sans-serif;max-width:46rem;margin:2rem auto;padding:0 1rem;color:#222}
pre{background:#f3f3f3;padding:.8rem;overflow-x:auto;border-radius:6px}code{font-size:.92em}
@media(prefers-color-scheme:dark){body{background:#151515;color:#ddd}pre{background:#262626}a{color:#8cf}}</style>
</head><body>
<h1><img src="deplex.png" alt="" width="48" height="48" style="vertical-align:middle"> Deplex Flatpak repository</h1>
<p>Version <strong>$VERSION</strong> for x86-64 and ARM64 Linux. Installing from here keeps the Deplex desktop app
up to date through your software centre or <code>flatpak update</code>.</p>
<h2>Install</h2>
<p>Open <a href="$APP.flatpakref">$APP.flatpakref</a> with your software centre, or run:</p>
<pre><code>flatpak install --user ${URL}$APP.flatpakref</code></pre>
<p>The GNOME runtime comes from Flathub, which is added if missing.</p>
<h2>Already installed from a .flatpak file?</h2>
<p>Bundles from 0.40.1 on carry this repository and update on their own. To move a 0.40.0 install over:</p>
<pre><code>flatpak remote-add --user --if-not-exists deplex ${URL}deplex.flatpakrepo
flatpak install --user --reinstall -y deplex $APP</code></pre>
<p>Your settings are kept.</p>
<h2>Signing key</h2>
<p>Commits and the summary are signed with <a href="deplex-flatpak.gpg">this key</a>, fingerprint
<code>$GPG_KEY_ID</code>. The same key is in the source tree at <code>desktop/flatpak/deplex-flatpak.gpg</code>.</p>
<p><a href="https://github.com/nrahkko/deplex">Source and other downloads</a></p>
</body></html>
EOF
echo "repository: $(ostree refs --repo="$REPO" | tr '\n' ' ')"
du -sh "$OUT"
