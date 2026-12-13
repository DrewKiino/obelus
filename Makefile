help:
	@echo "make run REPO=<path> | make view | make fixtures | make check"

view:
	node scripts/view-build.mjs

run: view
	cargo run -- $(REPO)

fixtures:
	cargo run -q -p obelus_fixtures -- .out/fixtures

check:
	cargo run -q -- check

.PHONY: help view run fixtures check
