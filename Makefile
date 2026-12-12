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
KUBECTL_VERSION := v1.37.4
KUBECTL_SHA256_arm64 := 8d1fa50cc2f7d4bce004a0fd91c3e4d25cb4f8af4ba72c0ca2f6087c594b4e70
KUBECTL_SHA256_amd64 := c05ca5243893c412800aae8f5fbec76408775bc4df5bff20c0d174cc8a51f410
KUBECTL_DIR := $(TARGET_DIR)/kubectl/$(KUBECTL_VERSION)
KUBECTL_ARCHS := $(if $(UNIVERSAL),arm64 amd64,$(if $(filter arm64,$(shell uname -m)),arm64,amd64))
KUBECTL := $(KUBECTL_ARCHS:%=$(KUBECTL_DIR)/%/kubectl)
ICON := $(TARGET_DIR)/macos/$(NAME).icns
INSTALL_DIR ?= /Applications
# Signs for this Mac only; set to a Developer ID to distribute the app.
SIGN_IDENTITY ?= -
# Notarizing requires a trusted time, which only comes with a real identity.
CODESIGN := codesign --force --sign "$(SIGN_IDENTITY)" $(if $(filter -,$(SIGN_IDENTITY)),,--timestamp)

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
	SAIL_VERSION="$(VERSION)" CARGO_TARGET_DIR="$(UNIVERSAL_DIR)" RUSTFLAGS="--remap-path-prefix=$(HOME)=~" \
		cargo build --release --locked $(ARCHS:%=--target %)
	mkdir -p $(dir $(BINARY))
	lipo -create -output $(BINARY) $(ARCHS:%="$(UNIVERSAL_DIR)/%/release/sail")
else
	SAIL_VERSION="$(VERSION)" cargo build --release --locked
endif

.PHONY: app
app: build $(ICON) $(KUBECTL) $(KUBECTL_DIR)/LICENSE ## Build the macOS app
	rm -rf $(APP)
	mkdir -p $(APP)/Contents/MacOS $(APP)/Contents/Resources
	cp $(BINARY) $(APP)/Contents/MacOS/sail
	lipo -create -output $(APP)/Contents/MacOS/kubectl $(KUBECTL)
	chmod 755 $(APP)/Contents/MacOS/kubectl
	cp LICENSE $(APP)/Contents/Resources/LICENSE.txt
	cp $(KUBECTL_DIR)/LICENSE $(APP)/Contents/Resources/kubectl-LICENSE.txt
	cp $(ICON) $(APP)/Contents/Resources/$(NAME).icns
	cp assets/icons/LICENSE $(APP)/Contents/Resources/Lucide-LICENSE.txt
	sed 's/@VERSION@/$(VERSION)/' assets/macos/Info.plist > $(APP)/Contents/Info.plist
	$(CODESIGN) --options runtime $(APP)/Contents/MacOS/kubectl
	$(CODESIGN) --options runtime $(APP)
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
	$(CODESIGN) $(DMG)
	rm -rf $(TARGET_DIR)/macos/dmg
	@echo "Built $(DMG)"

.PHONY: dist
dist: ## Build a disk image for both Apple silicon and Intel
	$(MAKE) dmg UNIVERSAL=1

# Never touches another cluster.
DEMO_KUBECTL := kubectl --context=orbstack
DEMO_HELM := helm --kube-context=orbstack
ARGOCD_VERSION := v3.6.6
HAS_ARGOCD := $(DEMO_KUBECTL) get crd applications.argoproj.io >/dev/null 2>&1

.PHONY: demo
demo: ## Run workloads to try Sail with in OrbStack's cluster
	$(DEMO_KUBECTL) apply -f dev/workloads
	# A Helm release with revisions to roll back to, where helm is.
	if command -v helm >/dev/null; then \
		for greeting in hello hi hey; do \
			$(DEMO_HELM) upgrade --install hello dev/helm/hello --namespace demo-helm \
				--create-namespace --history-max 5 --set greeting=$$greeting >/dev/null || exit 1; \
		done; \
		$(DEMO_KUBECTL) label namespace demo-helm app.kubernetes.io/part-of=sail-demo --overwrite; \
	fi
	# Argo CD applications, once `make demo-argocd` has installed it.
	if $(HAS_ARGOCD); then $(DEMO_KUBECTL) apply -f dev/argocd; fi

.PHONY: demo-argocd
demo-argocd: ## Install Argo CD in OrbStack's cluster too, with applications to try
	$(DEMO_KUBECTL) create namespace argocd --dry-run=client --output=yaml | $(DEMO_KUBECTL) apply -f -
	$(DEMO_KUBECTL) apply --server-side --namespace=argocd \
		-f https://raw.githubusercontent.com/argoproj/argo-cd/$(ARGOCD_VERSION)/manifests/install.yaml
	$(DEMO_KUBECTL) --namespace=argocd rollout status deployment argocd-repo-server --timeout=5m
	$(DEMO_KUBECTL) apply -f dev/argocd

.PHONY: demo-clean
demo-clean: ## Remove them again, with their data; Argo CD itself stays
	if $(HAS_ARGOCD); then $(DEMO_KUBECTL) delete --ignore-not-found -f dev/argocd; fi
	if command -v helm >/dev/null; then $(DEMO_HELM) uninstall hello --namespace demo-helm --ignore-not-found; fi
	$(DEMO_KUBECTL) delete namespace demo-helm --ignore-not-found
	$(DEMO_KUBECTL) delete --ignore-not-found -f dev/workloads

RECORD_DIR := $(TARGET_DIR)/record

.PHONY: record
record: ## Record the screenshots and the demo of the README, after `make demo`
	cargo build --manifest-path dev/record/Cargo.toml --target-dir $(RECORD_DIR)
	rm -rf $(RECORD_DIR)/home $(RECORD_DIR)/out
	mkdir -p "$(RECORD_DIR)/home/Library/Application Support/Sail" $(RECORD_DIR)/out
	cp dev/record/settings.json "$(RECORD_DIR)/home/Library/Application Support/Sail/"
	# The demo scales nginx to 3; its autoscaler brings it back to 2.
	$(DEMO_KUBECTL) -n demo-web scale deployment nginx --replicas=2
	$(DEMO_KUBECTL) -n demo-web rollout status deployment nginx
	# Another home, to leave the settings of Sail as they are.
	KUBECONFIG="$${KUBECONFIG:-$$HOME/.kube/config}" HOME="$(CURDIR)/$(RECORD_DIR)/home" \
		$(RECORD_DIR)/debug/record dev/record/demo.txt $(RECORD_DIR)/out
	cp $(RECORD_DIR)/out/*.png docs/images/
	cp $(RECORD_DIR)/out/demo.mp4 $(RECORD_DIR)/out/teaser.gif docs/

.PHONY: clean
clean: ## Remove the macOS build output
	rm -rf $(TARGET_DIR)/macos

$(ICON): assets/macos/icon.svg scripts/render-icon.swift
	rm -rf $(basename $@).iconset
	mkdir -p $(basename $@).iconset
	swift scripts/render-icon.swift $< $(basename $@).iconset
	iconutil --convert icns --output $@ $(basename $@).iconset
	rm -rf $(basename $@).iconset

# Only kept if the checksum is right.
$(KUBECTL_DIR)/%/kubectl:
	mkdir -p $(@D)
	curl --fail --silent --show-error --location --output $@.download \
		https://dl.k8s.io/release/$(KUBECTL_VERSION)/bin/darwin/$*/kubectl
	echo "$(KUBECTL_SHA256_$*)  $@.download" | shasum -a 256 --check --status
	mv $@.download $@

$(KUBECTL_DIR)/LICENSE:
	mkdir -p $(@D)
	curl --fail --silent --show-error --location --output $@.download \
		https://raw.githubusercontent.com/kubernetes/kubernetes/$(KUBECTL_VERSION)/LICENSE
	mv $@.download $@
