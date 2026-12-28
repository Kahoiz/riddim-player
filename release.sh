#!/bin/sh
# Builds Riddim for Windows and for the Mac and releases both, for installed
# ones to update to. Runs on a Mac, as nothing else can build for one, with
# Docker for the one for Windows. Takes a file that tells users what is new.
set -eu
notes=$(realpath "${1:?Give a file with what is new}")
[ -s "$notes" ]
cd "$(dirname "$0")"

if [ "$(uname)" != Darwin ]; then
    echo "Only a Mac can build Riddim for both" >&2
    exit 1
fi
if [ "$(git branch --show-current)" != main ] || [ -n "$(git status --porcelain)" ]; then
    echo "Only what is on main can be released" >&2
    exit 1
fi
git fetch --quiet origin main
commit=$(git rev-parse HEAD)
if [ "$commit" != "$(git rev-parse origin/main)" ]; then
    echo "main is not the same as on GitHub" >&2
    exit 1
fi
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' app/Cargo.toml | head -n 1)
tag="v$version"
# GitHub would take the commit of a tag that is there, not this one.
if [ -n "$(git ls-remote --tags origin "refs/tags/$tag")" ]; then
    echo "$tag is already there. Raise the version in app/Cargo.toml" >&2
    exit 1
fi

(cd app && cargo test --locked)
mac/package.sh
docker compose run --rm -T -w /app/app rust cargo build --release --locked --target x86_64-pc-windows-gnu
docker compose run --rm -T -w /app/app rust ./licences.sh

cd app/target
python3 -m zipfile -c Riddim-Windows.zip x86_64-pc-windows-gnu/release/riddim.exe
# Installed ones refuse what is not signed, so nothing goes out without it.
for archive in Riddim-Windows.zip Riddim-Mac.zip; do
    ../../sign.sh "$archive"
done
gh release create "$tag" Riddim-Windows.zip Riddim-Windows.zip.sig Riddim-Mac.zip Riddim-Mac.zip.sig licences.txt \
    --target "$commit" --title "Riddim $version" --notes-file "$notes"
