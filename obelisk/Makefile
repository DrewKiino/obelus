HOST_TRIPLE := $(shell rustc -vV | sed -n 's/^host: //p')
BUNDLE := ../target/debug/bundle/macos/Obelisk.app

help:
	@echo "make run | make app | make install | make lint"

bridge:
	cargo build -p obelisk_bridge
	mkdir -p binaries
	cmp -s ../target/debug/obelisk-bridge binaries/obelisk-bridge-$(HOST_TRIPLE) || cp ../target/debug/obelisk-bridge binaries/obelisk-bridge-$(HOST_TRIPLE)

run: bridge
	cargo run -p obelisk

app: bridge
	cargo tauri build --debug

install: app
	rm -rf /Applications/Obelisk.app
	cp -R $(BUNDLE) /Applications/Obelisk.app

lint: bridge
	cargo clippy -p obelisk -p obelisk_bridge -p obelisk_protocol -p diff_core -- -D warnings
	cargo fmt -p obelisk -p obelisk_bridge -p obelisk_protocol -p diff_core --check

.PHONY: help bridge run app install lint
