help:
	@echo "make run REPO=<path> | make view | make fixtures | make check | make hidden REPO=<path>"

view:
	node scripts/view-build.mjs

run: view
	cargo run -- $(REPO)

fixtures:
	cargo run -q -p obelus_fixtures -- .out/fixtures

check:
	cargo run -q -- check

hidden: view
	cargo build -q
	perl -e 'alarm 10; exec @ARGV' ./target/debug/obelus --hidden $(REPO); true

.PHONY: help view run fixtures check hidden
