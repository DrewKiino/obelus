SERVE_PID := $(HOME)/Library/Application Support/Obelus/serve.pid
INSTALLED := $(HOME)/.local/bin/obelus

help:
	@echo "make build | make install | make lint"

build:
	cargo build --release

stop-serve:
	@pid=$$(cat "$(SERVE_PID)" 2>/dev/null); if [ -n "$$pid" ] && ps -p $$pid -o command= | grep -q "obelus serve"; then kill $$pid; fi

install: build stop-serve
	mkdir -p $(dir $(INSTALLED))
	rm -f $(INSTALLED)
	cp target/release/obelus $(INSTALLED)

lint:
	cargo clippy --workspace -- -D warnings
	cargo fmt --all --check

.PHONY: help build stop-serve install lint
