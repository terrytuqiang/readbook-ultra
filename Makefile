export PATH := $(HOME)/.cargo/bin:$(PATH)

.PHONY: all dev build dmg test fmt check clean samples

all: build

dev:
	./node_modules/.bin/tauri dev

build:
	./node_modules/.bin/tauri build

dmg:
	./scripts/make_dmg.sh

test:
	cargo test --release --manifest-path src-tauri/Cargo.toml -- --nocapture

check:
	cargo check --manifest-path src-tauri/Cargo.toml --all-targets

samples:
	python3 scripts/make_demo_samples.py /tmp/rb-ultra-samples

clean:
	cargo clean --manifest-path src-tauri/Cargo.toml
