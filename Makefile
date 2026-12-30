.PHONY: core install build build-release build-ephemeral build-companion test test-ui test-packages test-companion clean run run-ephemeral run-board-demo run-companion run-companion-demo run-companion-device xcodegen provider-check

SCHEME := Flotilla
UNIT_TEST_SCHEME := Flotilla Unit Tests
UI_TEST_SCHEME := Flotilla UI Tests
# Default local invocation runs every UI test; CI can supply a disjoint shard.
UI_TEST_SELECTION ?= -only-testing:FlotillaUITests
EPHEMERAL_SCHEME := Flotilla Ephemeral
PROJECT := Flotilla.xcodeproj
DERIVED_DATA := build/DerivedData
EPHEMERAL_APP := $(DERIVED_DATA)/Build/Products/Ephemeral/Flotilla Ephemeral.app
COMPANION_SCHEME := FlotillaCompanion
COMPANION_APP := $(DERIVED_DATA)/Build/Products/Debug-iphonesimulator/FlotillaCompanion.app
COMPANION_BUNDLE_ID := com.niclassslua.flotilla.companion
# Any installed iPhone simulator name; override with `make run-companion SIMULATOR="iPhone 17"`.
LPAREN := (
SIMULATOR ?= $(shell xcrun simctl list devices available | grep -m1 iPhone | sed -E 's/^ +//; s/ [$(LPAREN)].*//')
# Boots the demo straight into a scripted state, e.g. `make run-companion-demo SCENARIO=stackedPermissions`.
SCENARIO ?=
# Debug signs with the developer's own team (see project.yml, "Screen Recording
# consent") so a clone or CI runner without that team/certificate needs to
# override signing on the command line, e.g.:
#   make build SIGNING_OVERRIDE="CODE_SIGNING_ALLOWED=NO CODE_SIGNING_REQUIRED=NO DEVELOPMENT_TEAM="
SIGNING_OVERRIDE ?=
# Extra xcodebuild flags for `make test` / `make test-ui`, e.g. CI's per-test timeout.
TEST_FLAGS ?=
# A local development team signs Ephemeral and the installed Release build
# with a stable identity so TCC grants (Documents access, Handy approval)
# survive rebuilds. Without the ignored local signing
# config, the project keeps its ad-hoc signing for CI and other contributors.
# The config is untracked, so it is read from the main checkout: a worktree
# `make install` would otherwise ship ad-hoc and silently void those grants.
MAIN_CHECKOUT := $(shell dirname "$$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" 2>/dev/null)
EPHEMERAL_DEVELOPMENT_TEAM := $(shell awk -F= '/^[[:space:]]*DEVELOPMENT_TEAM[[:space:]]*=/ {gsub(/[[:space:]]/, "", $$2); print $$2; exit}' "$(MAIN_CHECKOUT)/Config/CompanionSigning.local.xcconfig" 2>/dev/null)
EPHEMERAL_SIGNING_OVERRIDE ?= $(if $(EPHEMERAL_DEVELOPMENT_TEAM),CODE_SIGN_IDENTITY=Apple\ Development DEVELOPMENT_TEAM=$(EPHEMERAL_DEVELOPMENT_TEAM))
# Local/CI Release stays -O but uses incremental compilation (not wholemodule)
# and skips dSYMs, the unused Intel slice, and the compiler index store so warm
# `make install` rebuilds stay cheap. Override empty to force a universal:
#   make build-release RELEASE_BUILD_FLAGS=
# Shipping universals/dSYMs still go through `make archive`.
RELEASE_BUILD_FLAGS ?= ONLY_ACTIVE_ARCH=YES COMPILER_INDEX_STORE_ENABLE=NO SWIFT_COMPILATION_MODE=incremental DEBUG_INFORMATION_FORMAT=dwarf

# Rust core (docs/rust-core.md) → Packages/FlotillaCore: the xcframework plus
# UniFFI's Swift bindings. Both are build outputs; every xcodebuild target runs
# this first because project.yml references the package. Apple Silicon only.
# Outputs are only replaced when their content changed, so Xcode stays incremental.
# Prefer Rustup shims for both cargo and rustc so core/rust-toolchain.toml applies.
export PATH := $(HOME)/.cargo/bin:$(PATH)
CORE_PKG := Packages/FlotillaCore
CORE_OUT := core/target/swift
# CI may reuse a content-keyed generated XCFramework and bindings. Local builds
# and archives always build the real core unless explicitly opting into this.
CORE_PREBUILT ?= 0
CORE_BINDGEN ?= cargo run --locked -q --profile bindgen -p flotilla-uniffi-bindgen --
ifeq ($(CORE_PREBUILT),1)
core:
	@test -s $(CORE_PKG)/FlotillaCoreFFI.xcframework/Info.plist
	@test -s $(CORE_PKG)/FlotillaCoreFFI.xcframework/macos-arm64/libflotilla_core.a
	@test -s $(CORE_PKG)/FlotillaCoreFFI.xcframework/macos-arm64/Headers/FlotillaCoreFFI.h
	@test -s $(CORE_PKG)/FlotillaCoreFFI.xcframework/macos-arm64/Headers/module.modulemap
	@test -s $(CORE_PKG)/Sources/FlotillaCore/Generated/FlotillaCore.swift
else
core:
	cd core && cargo build --locked --release --features ffi
	# Bindgen is a short-lived build tool, not a shipping library. Build it
	# separately in the fast bindgen profile instead of recompiling core with CLI
	# features under full release LTO.
	cd core && $(CORE_BINDGEN) \
		generate --library target/release/libflotilla_core.dylib --language swift --out-dir target/swift
	rm -rf $(CORE_OUT)/headers $(CORE_OUT)/FlotillaCoreFFI.xcframework
	mkdir -p $(CORE_OUT)/headers $(CORE_PKG)/Sources/FlotillaCore/Generated
	cp $(CORE_OUT)/FlotillaCoreFFI.h $(CORE_OUT)/headers/
	cp $(CORE_OUT)/FlotillaCoreFFI.modulemap $(CORE_OUT)/headers/module.modulemap
	xcodebuild -create-xcframework -library core/target/release/libflotilla_core.a \
		-headers $(CORE_OUT)/headers -output $(CORE_OUT)/FlotillaCoreFFI.xcframework >/dev/null
	rsync -a --checksum --delete $(CORE_OUT)/FlotillaCoreFFI.xcframework/ $(CORE_PKG)/FlotillaCoreFFI.xcframework/
	cmp -s $(CORE_OUT)/FlotillaCore.swift $(CORE_PKG)/Sources/FlotillaCore/Generated/FlotillaCore.swift || \
		cp $(CORE_OUT)/FlotillaCore.swift $(CORE_PKG)/Sources/FlotillaCore/Generated/FlotillaCore.swift
endif

xcodegen: core
	@if [ ! -f "$(PROJECT)/project.pbxproj" ] || [ "project.yml" -nt "$(PROJECT)/project.pbxproj" ]; then \
		xcodegen generate; \
	fi

build: xcodegen
	xcodebuild \
		-project $(PROJECT) \
		-scheme $(SCHEME) \
		-configuration Debug \
		-destination 'platform=macOS' \
		-derivedDataPath $(DERIVED_DATA) \
		$(SIGNING_OVERRIDE) \
		build

build-release: xcodegen
	xcodebuild \
		-project $(PROJECT) \
		-scheme $(SCHEME) \
		-configuration Release \
		-destination 'platform=macOS,arch=arm64' \
		-derivedDataPath $(DERIVED_DATA) \
		$(RELEASE_BUILD_FLAGS) \
		$(EPHEMERAL_SIGNING_OVERRIDE) \
		build

build-ephemeral: xcodegen
	xcodebuild \
		-project $(PROJECT) \
		-scheme "$(EPHEMERAL_SCHEME)" \
		-configuration Ephemeral \
		-destination 'platform=macOS' \
		-derivedDataPath $(DERIVED_DATA) \
		$(EPHEMERAL_SIGNING_OVERRIDE) \
		build

build-companion: xcodegen
	xcodebuild \
		-project $(PROJECT) \
		-scheme $(COMPANION_SCHEME) \
		-configuration Debug \
		-destination 'generic/platform=iOS Simulator' \
		-derivedDataPath $(DERIVED_DATA) \
		build

test: xcodegen
	xcodebuild \
		-project $(PROJECT) \
		-scheme "$(UNIT_TEST_SCHEME)" \
		-configuration Debug \
		-destination 'platform=macOS' \
		-derivedDataPath $(DERIVED_DATA) \
		-parallel-testing-enabled YES \
		-maximum-parallel-testing-workers 4 \
		$(SIGNING_OVERRIDE) \
		$(TEST_FLAGS) \
		test -only-testing:FlotillaUnitTests

# The local packages with standalone SwiftPM test targets. Unlike the app
# test bundle, these do not require Xcode UI-test infrastructure or an app host.
test-packages: core
	cd core && cargo test
	cd $(CORE_PKG) && swift test
	cd Packages/CompanionKit && swift test
	cd Packages/TerminalKit && swift test
	cd Packages/TranscriptKit && swift test

test-ui: xcodegen
	xcodebuild \
		-project $(PROJECT) \
		-scheme "$(UI_TEST_SCHEME)" \
		-configuration Debug \
		-destination 'platform=macOS' \
		-derivedDataPath $(DERIVED_DATA) \
		-parallel-testing-enabled NO \
		$(SIGNING_OVERRIDE) \
		$(TEST_FLAGS) \
		test $(UI_TEST_SELECTION)

# `make archive DEVELOPER_ID=1` signs for distribution (timestamped, as
# notarization requires). Needs the "Developer ID Application" certificate in
# a keychain; release-dmg.yml imports it from a secret first.
ARCHIVE_SIGNING_OVERRIDE ?= $(if $(DEVELOPER_ID),CODE_SIGN_STYLE=Manual CODE_SIGN_IDENTITY=Developer\ ID\ Application DEVELOPMENT_TEAM=UWAHVC4JTL OTHER_CODE_SIGN_FLAGS=--timestamp)
archive: xcodegen
	xcodebuild \
		-project $(PROJECT) \
		-scheme $(SCHEME) \
		-configuration Release \
		-destination 'generic/platform=macOS' \
		-derivedDataPath $(DERIVED_DATA) \
		-archivePath build/Flotilla.xcarchive \
		$(ARCHIVE_SIGNING_OVERRIDE) \
		archive

# Release build, then replace /Applications/Flotilla.app with it.
#
# Inside a Flotilla session (FLOTILLA_HOST_APP is set) the app is left
# running: quitting it would end the very session running this target and
# every other one. The bundle is swapped by rename instead, so the running
# process keeps its open files, and the app offers a relaunch on its own.
#
# The replaced bundle must NOT be deleted while that process still runs:
# tccd resolves the requesting app via its executable's path, and once the
# file is unlinked it fails (`proc_pidpath_audittoken() ... No such file`)
# and denies Documents/Desktop/Downloads until relaunch. Old bundles are
# parked in REPLACED_APPS and pruned once nothing runs from them.
INSTALLED_APP := /Applications/Flotilla.app
REPLACED_APPS := $(HOME)/Library/Caches/Flotilla/replaced-builds
install: build-release
	@if [ -n "$$FLOTILLA_HOST_APP" ]; then \
		echo "Inside a Flotilla session: installing without quitting Flotilla; it will offer to relaunch."; \
	else \
		pgrep -x Flotilla >/dev/null && osascript -e 'tell application id "com.niclassslua.flotilla" to quit' || true; \
	fi
	rm -rf "$(INSTALLED_APP).new" "$(INSTALLED_APP).old"
	mkdir -p "$(REPLACED_APPS)"
	for old in "$(REPLACED_APPS)"/*.app; do \
		[ -e "$$old" ] || continue; \
		lsof -t "$$old/Contents/MacOS/Flotilla" >/dev/null 2>&1 || rm -rf "$$old"; \
	done
	ditto "$(DERIVED_DATA)/Build/Products/Release/Flotilla.app" "$(INSTALLED_APP).new"
	if [ -e "$(INSTALLED_APP)" ]; then mv "$(INSTALLED_APP)" "$(REPLACED_APPS)/Flotilla-$$(date +%Y%m%d-%H%M%S).app"; fi
	mv "$(INSTALLED_APP).new" "$(INSTALLED_APP)"

run: build
	open "$(DERIVED_DATA)/Build/Products/Debug/Flotilla.app"

run-ephemeral: build-ephemeral
	open "$(EPHEMERAL_APP)"

# Ephemeral app on a throwaway in-memory database seeded with a fleet that
# covers every session status, waiting reason, and agent. Launched through
# the binary rather than `open` because `open` does not forward environment
# variables. Never touches the real session store.
run-board-demo: build-ephemeral
	FLOTILLA_DEMO_DATA=1 "$(EPHEMERAL_APP)/Contents/MacOS/Flotilla Ephemeral" &

# iOS companion in the simulator, connecting to real Macs.
run-companion: build-companion
	xcrun simctl boot "$(SIMULATOR)" 2>/dev/null || true
	open -b com.apple.iphonesimulator 2>/dev/null || true
	xcrun simctl install "$(SIMULATOR)" "$(COMPANION_APP)"
	xcrun simctl launch --terminate-running-process "$(SIMULATOR)" $(COMPANION_BUNDLE_ID)

# The companion on a connected iPhone. Needs Config/CompanionSigning.local.xcconfig
# with DEVELOPMENT_TEAM (docs/companion.md, "Running on an iPhone").
DEVICE ?= $(shell xcrun devicectl list devices 2>/dev/null | awk '/physical/ && /connected/ {for (i=1;i<=NF;i++) if ($$i ~ /^[0-9A-F]{8}-[0-9A-F]{16}$$/) {print $$i; exit}}')
DEVICE_APP := $(DERIVED_DATA)/Build/Products/Debug-iphoneos/FlotillaCompanion.app

run-companion-device: xcodegen
	@test -n "$(DEVICE)" || (echo "No connected iPhone found. Connect one or pass DEVICE=<udid>." && exit 1)
	xcodebuild \
		-project $(PROJECT) \
		-scheme $(COMPANION_SCHEME) \
		-configuration Debug \
		-destination 'id=$(DEVICE)' \
		-derivedDataPath $(DERIVED_DATA) \
		-allowProvisioningUpdates \
		build
	xcrun devicectl device install app --device $(DEVICE) "$(DEVICE_APP)"
	xcrun devicectl device process launch --device $(DEVICE) $(COMPANION_BUNDLE_ID)

# The companion on its fixture fleet and scripted scenarios — no Mac needed.
run-companion-demo: build-companion
	xcrun simctl boot "$(SIMULATOR)" 2>/dev/null || true
	open -b com.apple.iphonesimulator 2>/dev/null || true
	xcrun simctl install "$(SIMULATOR)" "$(COMPANION_APP)"
	xcrun simctl launch --terminate-running-process "$(SIMULATOR)" $(COMPANION_BUNDLE_ID) -demo $(if $(SCENARIO),-scenario $(SCENARIO))

# Simulator processes can't read ~/Documents, where build/ usually lives, so the
# test host would hang loading XCTest from there. Build tests outside it.
COMPANION_TEST_DERIVED_DATA := $(HOME)/Library/Developer/Xcode/DerivedData/FlotillaCompanionTests

test-companion: xcodegen
	cd Packages/CompanionKit && swift test
	xcodebuild \
		-project $(PROJECT) \
		-scheme $(COMPANION_SCHEME) \
		-destination 'platform=iOS Simulator,name=$(SIMULATOR)' \
		-derivedDataPath "$(COMPANION_TEST_DERIVED_DATA)" \
		-test-timeouts-enabled YES \
		test

# Manual provider version drift check (documented vs installed; optional upstream).
#   make provider-check
#   make provider-check ARGS='--upstream'
#   make provider-check ARGS='--upstream --notes'       # digest
#   make provider-check ARGS='--notes-full'             # full bodies
#   make provider-check ARGS='--upstream --snapshot codex-cli'
#   make provider-check ARGS='--strict'   # non-zero exit on drift
provider-check:
	Scripts/provider-check.sh $(ARGS)

clean:
	xcodebuild \
		-project $(PROJECT) \
		-scheme $(SCHEME) \
		clean
	rm -rf $(DERIVED_DATA) build
