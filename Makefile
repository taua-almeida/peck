# peck — build and install (node N15).
#
# make            release build
# make install    install binary, icons, desktop entry (PREFIX, DESTDIR)
# make uninstall  remove everything install put there
#
# No network access beyond what cargo itself needs to build; no updater,
# no telemetry.

PREFIX ?= /usr/local
DESTDIR ?=

BINDIR      := $(DESTDIR)$(PREFIX)/bin
APPSDIR     := $(DESTDIR)$(PREFIX)/share/applications
ICONROOT    := $(DESTDIR)$(PREFIX)/share/icons/hicolor
PNG_SIZES   := 16x16 24x24 32x32 64x64

.PHONY: build install uninstall clean

build:
	cargo build --release

install: build
	install -Dm755 target/release/peck $(BINDIR)/peck
	# Named after the app id so Wayland compositors match the window to
	# its icon (app id: org.peck.peck). Exec gets the absolute path:
	# launchers such as uwsm resolve it outside the user's shell PATH.
	install -dm755 $(APPSDIR)
	sed 's|^Exec=peck$$|Exec=$(PREFIX)/bin/peck|' assets/peck.desktop \
		> $(APPSDIR)/org.peck.peck.desktop
	chmod 644 $(APPSDIR)/org.peck.peck.desktop
	for size in $(PNG_SIZES); do \
		install -Dm644 assets/icons/hicolor/$$size/apps/peck.png \
			$(ICONROOT)/$$size/apps/peck.png; \
		install -Dm644 assets/icons/hicolor/$$size/apps/peck-active.png \
			$(ICONROOT)/$$size/apps/peck-active.png; \
	done
	install -Dm644 assets/icons/hicolor/scalable/apps/peck.svg \
		$(ICONROOT)/scalable/apps/peck.svg
	install -Dm644 assets/icons/hicolor/scalable/apps/peck-active.svg \
		$(ICONROOT)/scalable/apps/peck-active.svg
	install -Dm644 assets/icons/hicolor/symbolic/apps/peck-symbolic.svg \
		$(ICONROOT)/symbolic/apps/peck-symbolic.svg
	-gtk-update-icon-cache -q $(ICONROOT) 2>/dev/null || true
	-update-desktop-database -q $(APPSDIR) 2>/dev/null || true

uninstall:
	rm -f $(BINDIR)/peck
	rm -f $(APPSDIR)/org.peck.peck.desktop
	for size in $(PNG_SIZES); do \
		rm -f $(ICONROOT)/$$size/apps/peck.png \
			$(ICONROOT)/$$size/apps/peck-active.png; \
	done
	rm -f $(ICONROOT)/scalable/apps/peck.svg \
		$(ICONROOT)/scalable/apps/peck-active.svg \
		$(ICONROOT)/symbolic/apps/peck-symbolic.svg
	-gtk-update-icon-cache -q $(ICONROOT) 2>/dev/null || true
	-update-desktop-database -q $(APPSDIR) 2>/dev/null || true

clean:
	cargo clean
