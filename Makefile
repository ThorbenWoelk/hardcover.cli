.PHONY: start stop restart check test build

start:
	./start_app.sh

stop:
	./end_app.sh

restart: stop start

check:
	cargo check

test:
	cargo test

build:
	cargo build
