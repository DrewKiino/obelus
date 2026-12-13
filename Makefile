help:
	@echo "make run | make view"

view:
	node scripts/view-build.mjs

run: view
	cargo run

.PHONY: help view run
