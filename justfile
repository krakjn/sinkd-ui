mod pkg

_:
    just --list

build:
    cargo build --release

run:
    cargo run --release
