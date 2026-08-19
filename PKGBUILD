# peck — personal PKGBUILD for Omarchy / Arch (node N15).
#
# Build from a local checkout: run `makepkg -si` from the repository root.
# No install-time network access, no updater.

pkgname=peck
pkgver=0.1.0
pkgrel=1
pkgdesc="Personal autoclicker for Wayland (Hyprland), GTK4"
arch=('x86_64')
url="https://github.com/taua-almeida/peck"
license=('MIT')
depends=('gtk4' 'glib2')
makedepends=('cargo')
options=('!lto')

pkgver() {
  cd "$startdir"
  git describe --tags --always 2>/dev/null | sed 's/^done\///; s/[^a-zA-Z0-9.]/./g' \
    || echo 0.1.0
}

build() {
  cd "$startdir"
  cargo build --release --locked
}

check() {
  cd "$startdir"
  cargo test --release --locked
}

package() {
  cd "$startdir"
  make DESTDIR="$pkgdir" PREFIX=/usr install
}
