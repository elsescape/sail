# Run `make help` for the targets.

NAME := Sail
VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
TARGET_DIR := target
ARCHS := aarch64-apple-darwin x86_64-apple-darwin
# Outside the home folder, as compiled shaders contain the path they were built in.
UNIVERSAL_DIR ?= $(shell getconf DARWIN_USER_TEMP_DIR)sail-build
BINARY := $(TARGET_DIR)/$(if $(UNIVERSAL),universal,release)/sail
APP := $(TARGET_DIR)/macos/$(NAME).app
DMG := $(TARGET_DIR)/macos/$(NAME)-$(VERSION).dmg
ICON := $(TARGET_DIR)/macos/$(NAME).icns
INSTALL_DIR ?= /Applications
# Signs for this Mac only; set to a Developer ID to distribute the app.
SIGN_IDENTITY ?= -

.DEFAULT_GOAL := help

.PHONY: help
help: ## List the targets
	@awk -F ':.*## ' '/^[a-z-]+:.*## / { printf "  %-10s %s\n", $$1, $$2 }' $(MAKEFILE_LIST)

.PHONY: run
run: ## Run a debug build
	cargo run

.PHONY: check
check: ## Check formatting, lints and tests
	cargo fmt --check
	cargo clippy -- -D warnings
	cargo clippy --all-targets -- -D warnings
	cargo test

.PHONY: build
build: ## Build the release binary
ifdef UNIVERSAL
	rustup target add $(ARCHS)
	# Keeps the name of whoever builds this out of the binary.
	CARGO_TARGET_DIR="$(UNIVERSAL_DIR)" RUSTFLAGS="--remap-path-prefix=$(HOME)=~" \
		cargo build --release --locked $(ARCHS:%=--target %)
	mkdir -p $(dir $(BINARY))
	lipo -create -output $(BINARY) $(ARCHS:%="$(UNIVERSAL_DIR)/%/release/sail")
else
	cargo build --release --locked
endif

.PHONY: app
app: build $(ICON) ## Build the macOS app
	rm -rf $(APP)
	mkdir -p $(APP)/Contents/MacOS $(APP)/Contents/Resources
	cp $(BINARY) $(APP)/Contents/MacOS/sail
	cp $(ICON) $(APP)/Contents/Resources/$(NAME).icns
	cp assets/icons/LICENSE $(APP)/Contents/Resources/Lucide-LICENSE.txt
	sed 's/@VERSION@/$(VERSION)/' assets/macos/Info.plist > $(APP)/Contents/Info.plist
	codesign --force --options runtime --sign "$(SIGN_IDENTITY)" $(APP)
	@echo "Built $(APP)"

.PHONY: open
open: app ## Build and open the macOS app
	open $(APP)

.PHONY: install
install: app ## Install the macOS app (INSTALL_DIR=/Applications)
	rm -rf "$(INSTALL_DIR)/$(NAME).app"
	cp -R $(APP) "$(INSTALL_DIR)/"

.PHONY: dmg
dmg: app ## Build a disk image
	rm -rf $(TARGET_DIR)/macos/dmg $(DMG)
	mkdir -p $(TARGET_DIR)/macos/dmg
	cp -R $(APP) $(TARGET_DIR)/macos/dmg/
	ln -s /Applications $(TARGET_DIR)/macos/dmg/Applications
	hdiutil create -quiet -volname $(NAME) -srcfolder $(TARGET_DIR)/macos/dmg -format UDZO $(DMG)
	rm -rf $(TARGET_DIR)/macos/dmg
	@echo "Built $(DMG)"

.PHONY: dist
dist: ## Build a disk image for both Apple silicon and Intel
	$(MAKE) dmg UNIVERSAL=1

.PHONY: clean
clean: ## Remove the macOS build output
	rm -rf $(TARGET_DIR)/macos

$(ICON): assets/macos/icon.svg scripts/render-icon.swift
	rm -rf $(basename $@).iconset
	mkdir -p $(basename $@).iconset
	swift scripts/render-icon.swift $< $(basename $@).iconset
	iconutil --convert icns --output $@ $(basename $@).iconset
	rm -rf $(basename $@).iconset
