LSREGISTER := /System/Library/Frameworks/CoreServices.framework/Versions/A/Frameworks/LaunchServices.framework/Versions/A/Support/lsregister
RUNNING_PID := $(HOME)/Library/Application Support/Obelus/serve.pid
BUILT_APP := target/release/bundle/macos/Obelus.app
INSTALLED_APP := /Applications/Obelus.app
CLI_LINK := $(HOME)/.local/bin/obelus
ICON_CATALOG := target/icon-catalog
RELEASE_ZIP := target/release/bundle/Obelus.zip
APPLE_SIGNING_IDENTITY ?= $(or $(shell security find-identity -v -p codesigning | sed -n 's/.*"\(Developer ID Application[^"]*\)".*/\1/p' | head -1),-)
export APPLE_SIGNING_IDENTITY
SIGNING_KEYCHAIN ?=

help:
	@echo "make build | make install | make release | make sign | make notarize | make icons | make lint"

build:
	cargo tauri build

stop:
	@pid=$$(cat "$(RUNNING_PID)" 2>/dev/null); if [ -n "$$pid" ] && ps -p $$pid -o command= | grep -qi "obelus"; then kill $$pid; fi

release: build sign notarize

sign:
	codesign --force --options runtime --timestamp --sign "$(APPLE_SIGNING_IDENTITY)" $(if $(SIGNING_KEYCHAIN),--keychain "$(SIGNING_KEYCHAIN)") "$(BUILT_APP)"
	codesign --verify --strict --verbose=2 "$(BUILT_APP)"

notarize:
	rm -f "$(RELEASE_ZIP)"
	ditto -c -k --sequesterRsrc --keepParent "$(BUILT_APP)" "$(RELEASE_ZIP)"
	xcrun notarytool submit "$(RELEASE_ZIP)" --key "$(APPLE_API_KEY_PATH)" --key-id "$(APPLE_API_KEY)" --issuer "$(APPLE_API_ISSUER)" --wait
	xcrun stapler staple "$(BUILT_APP)"
	spctl --assess --type execute --verbose "$(BUILT_APP)"
	rm -f "$(RELEASE_ZIP)"
	ditto -c -k --sequesterRsrc --keepParent "$(BUILT_APP)" "$(RELEASE_ZIP)"

install: build stop
	-$(LSREGISTER) -u "$(BUILT_APP)"
	rm -rf "$(INSTALLED_APP)"
	mv "$(BUILT_APP)" "$(INSTALLED_APP)"
	$(LSREGISTER) -f "$(INSTALLED_APP)"
	mkdir -p "$(dir $(CLI_LINK))"
	ln -sfn "$(INSTALLED_APP)/Contents/MacOS/Obelus" "$(CLI_LINK)"

icons:
	rm -rf $(ICON_CATALOG)
	mkdir -p $(ICON_CATALOG)
	xcrun actool icons/AppIcon.icon --compile $(ICON_CATALOG) --platform macosx --minimum-deployment-target 26.0 --app-icon AppIcon --output-partial-info-plist $(ICON_CATALOG)/partial.plist
	cp $(ICON_CATALOG)/Assets.car icons/Assets.car
	cp $(ICON_CATALOG)/AppIcon.icns icons/icon.icns
	iconutil -c iconset $(ICON_CATALOG)/AppIcon.icns -o $(ICON_CATALOG)/AppIcon.iconset
	cp $(ICON_CATALOG)/AppIcon.iconset/icon_128x128@2x.png icons/icon.png

lint:
	cargo clippy --workspace -- -D warnings
	cargo fmt --all --check

.PHONY: help build stop release sign notarize install icons lint
