NAME        := fclip
VERSION     := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
CARGO       ?= cargo
CARGOFLAGS  ?= --release
INSTALL     ?= install
TARGET_DIR  ?= target/release

# rustup's musl target links statically by default, and a static binary can't
# load the graphics libraries the window needs.
ifneq ($(findstring musl,$(shell rustc -vV 2>/dev/null | sed -n 's/^host: //p')),)
  export RUSTFLAGS += -C target-feature=-crt-static
endif

ifeq ($(origin PREFIX), undefined)
  ifneq ($(strip $(DESTDIR)),)
    PREFIX := /usr
  else ifeq ($(shell id -u), 0)
    PREFIX := /usr/local
  else
    PREFIX := $(HOME)/.local
  endif
endif

BINDIR      := $(DESTDIR)$(PREFIX)/bin
DATADIR     := $(DESTDIR)$(PREFIX)/share
APPSDIR     := $(DATADIR)/applications
ICONSDIR    := $(DATADIR)/icons/hicolor/512x512/apps
SOUNDSDIR   := $(DATADIR)/sounds/$(NAME)
LICENSEDIR  := $(DATADIR)/licenses/$(NAME)

.PHONY: all build install uninstall clean

all: build

build:
	$(CARGO) build $(CARGOFLAGS)

install:
	@BIN_SRC="$(TARGET_DIR)/fclip"; \
	if [ ! -f "$$BIN_SRC" ] && [ -f "target/x86_64-unknown-linux-gnu/release/fclip" ]; then \
		BIN_SRC="target/x86_64-unknown-linux-gnu/release/fclip"; \
	elif [ ! -f "$$BIN_SRC" ] && [ -f "target/x86_64-unknown-linux-musl/release/fclip" ]; then \
		BIN_SRC="target/x86_64-unknown-linux-musl/release/fclip"; \
	fi; \
	if [ ! -f "$$BIN_SRC" ]; then \
		echo "Binary not found, building release first..."; \
		$(CARGO) build $(CARGOFLAGS); \
		BIN_SRC="$(TARGET_DIR)/fclip"; \
	fi; \
	$(INSTALL) -Dm755 "$$BIN_SRC" "$(BINDIR)/fclip"; \
	ln -sf fclip "$(BINDIR)/fclip"
	$(INSTALL) -Dm644 assets/icon.png "$(ICONSDIR)/fclip.png"
	$(INSTALL) -Dm644 assets/fclip.svg "$(DATADIR)/icons/hicolor/scalable/apps/fclip.svg"
	$(INSTALL) -Dm644 assets/fclip-symbolic.svg "$(DATADIR)/icons/hicolor/symbolic/apps/fclip-symbolic.svg"
	$(INSTALL) -Dm644 assets/shutter.ogg "$(SOUNDSDIR)/shutter.ogg"
	$(INSTALL) -Dm644 LICENSE "$(LICENSEDIR)/LICENSE"
	@mkdir -p "$(APPSDIR)"
	@printf "[Desktop Entry]\nName=fclip\nComment=Modern Gameplay Replay & Lossless Clipping Studio\nExec=%s/bin/fclip --gui\nIcon=fclip\nTerminal=false\nType=Application\nCategories=AudioVideo;Video;Recorder;\nKeywords=replay;record;screen;clip;gaming;gpu;\nStartupWMClass=fclip\n" "$(PREFIX)" > "$(APPSDIR)/fclip.desktop"
	@chmod 644 "$(APPSDIR)/fclip.desktop"
	@if [ -z "$(DESTDIR)" ]; then \
		command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database "$(APPSDIR)" 2>/dev/null || true; \
		command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -f -t "$(DATADIR)/icons/hicolor" 2>/dev/null || true; \
	fi
	@echo "Installed fclip $(VERSION) to $(BINDIR)/fclip"

uninstall:
	rm -f "$(BINDIR)/fclip" "$(BINDIR)/fclip"
	rm -f "$(APPSDIR)/fclip.desktop"
	rm -f "$(ICONSDIR)/fclip.png"
	rm -f "$(DATADIR)/icons/hicolor/scalable/apps/fclip.svg" "$(DATADIR)/icons/hicolor/symbolic/apps/fclip-symbolic.svg"
	rm -rf "$(SOUNDSDIR)" "$(LICENSEDIR)"
	@echo "Uninstalled fclip from $(PREFIX)"

clean:
	$(CARGO) clean
	rm -rf dist
