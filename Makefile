.PHONY: test run build docker

test:
	cargo test

run:
	PORT=8080 cargo run --release

build:
	cargo build --release

docker:
	docker build -t flamegraph-fold-lab:local .
	docker run --rm -p 8080:8080 flamegraph-fold-lab:local
