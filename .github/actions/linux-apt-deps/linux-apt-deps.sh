#!/usr/bin/env bash
# The two shell steps of action.yml. Reads the package names from $PACKAGES.
#
#   key      write key= and prefix= to $GITHUB_OUTPUT
#   install  install from the restored .deb files, or from the mirrors when
#            that fails; write source= and debs= to $GITHUB_OUTPUT
set -euo pipefail

deb_dir="$HOME/.cache/linux-apt-deps"
read -r -d '' -a packages <<<"${PACKAGES:-}" || true
[ "${#packages[@]}" -gt 0 ] || { echo "linux-apt-deps: no packages given" >&2; exit 1; }
for package in "${packages[@]}"; do
  [[ $package =~ ^[a-z0-9][a-z0-9+.-]*$ ]] ||
    { echo "linux-apt-deps: bad package name: $package" >&2; exit 1; }
done

key() {
  local release list prefix
  # shellcheck source=/dev/null
  release="$(. "${OS_RELEASE:-/etc/os-release}" && echo "$ID$VERSION_ID")"
  list="$(printf '%s\n' "${packages[@]}" | LC_ALL=C sort -u | sha256sum | cut -c1-16)"
  prefix="linux-apt-v1-$RUNNER_OS-$RUNNER_ARCH-$release-$list-"
  # ImageVersion is set on hosted runners. The .deb files are what one image
  # lacked, so they are only sure to fit that image.
  {
    echo "prefix=$prefix"
    echo "key=$prefix${ImageVersion:-unknown}"
  } | tee -a "$GITHUB_OUTPUT"
}

all_installed() {
  local package
  for package in "${packages[@]}"; do
    [ "$(dpkg-query -W -f='${db:Status-Status}' "$package" 2>/dev/null)" = installed ] ||
      { echo "linux-apt-deps: $package is not installed"; return 1; }
  done
}

# apt settles the whole set before it unpacks anything, so .deb files that no
# longer fit this image fail here with the system untouched. With no package
# sources it cannot go to a mirror for a missing one (--no-download also
# refuses local files).
from_cache() {
  sudo apt-get install -y --no-install-recommends \
    -o Dir::Etc::sourcelist=/dev/null \
    -o Dir::Etc::sourceparts=/dev/null \
    -o APT::Sandbox::User=root \
    "$deb_dir"/*.deb &&
    all_installed
}

from_mirrors() {
  rm -rf "$deb_dir"
  mkdir -p "$deb_dir/partial"
  sudo apt-get update
  # Sandbox::User: the _apt user cannot read a private home directory.
  # --fix-broken: a cached install may have stopped halfway.
  sudo apt-get install -y --fix-broken --no-install-recommends \
    -o Dir::Cache::archives="$deb_dir" \
    -o APT::Keep-Downloaded-Packages=true \
    -o APT::Sandbox::User=root \
    "${packages[@]}"
  # apt leaves these as root's; the cache step runs as the runner user.
  sudo rm -rf "$deb_dir/partial" "$deb_dir/lock"
}

count_debs() { find "$deb_dir" -maxdepth 1 -name '*.deb' 2>/dev/null | wc -l | tr -d ' '; }

install() {
  local source=mirrors
  if [ "${REFRESH:-false}" != true ] && [ "$(count_debs)" -gt 0 ]; then
    if from_cache; then
      source=cache
    else
      echo "::warning::linux-apt-deps: the cached .deb files did not install, using the mirrors"
      sudo dpkg --configure -a || true
    fi
  fi
  if [ "$source" = mirrors ]; then from_mirrors; fi
  {
    echo "source=$source"
    echo "debs=$(count_debs)"
  } | tee -a "$GITHUB_OUTPUT"
}

case "${1:-}" in
  key) key ;;
  install) install ;;
  *) echo "usage: linux-apt-deps.sh key|install" >&2; exit 2 ;;
esac
