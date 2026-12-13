help:
	@echo "make run | make view | make fixtures"

view:
	node scripts/view-build.mjs

run: view
	cargo run

fixtures:
	cargo run -q -p obelus_fixtures -- .out/fixtures

.PHONY: help view run fixtures
