.PHONY: help web build install run check web-check

help:
	@echo "Auauah: one page for all the Amaru Light bots on a machine"
	@echo "  make build      build the page and the release binary (needs Rust and Node.js)"
	@echo "  make install    build, then copy auauah to PREFIX/bin (default ~/.local)"
	@echo "  make run        build and run it"
	@echo "  make check      format check, lint and test (Rust)"
	@echo "  make web-check  type check, lint, format check, test and build the page"

PREFIX ?= $(HOME)/.local

web:
	cd web && npm ci && npm run build

build: web
	cargo build --release --locked

install: build
	install -d "$(PREFIX)/bin"
	install -m 755 target/release/auauah "$(PREFIX)/bin/auauah"

run: build
	./target/release/auauah

check:
	cargo fmt -- --check
	cargo clippy --locked --all-targets -- -D warnings
	cargo test --locked

web-check:
	cd web && npm ci && npm run typecheck && npm run lint && npm run format:check && npm test && npm run build
