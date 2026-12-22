set shell := ["bash", "-euo", "pipefail", "-c"]

# Evaluate the container engine probe only for recipes that use it
set lazy

alias b := build
alias c := check
alias f := fmt
alias r := run
alias t := test

# List available recipes
default:
    @just --list

# Run the full pre-commit workflow
[group("checks")]
ci: check test-doc

# Run formatting, Clippy, test, and documentation checks
[group("checks")]
check: fmt-check codegen-check clippy test doc layers deny

# Format the crate
[group("checks")]
fmt:
    cargo fmt --all

# Fail if anything is unformatted
[group("checks")]
fmt-check:
    cargo fmt --all -- --check

# Lint all targets
[group("checks")]
clippy:
    cargo clippy --locked --workspace --all-features --all-targets -- --deny warnings

# Run the test suite
[group("checks")]
test *ARGS:
    cargo nextest run --locked --workspace --all-features --no-tests=fail {{ ARGS }}

# Run local divan wall-clock benchmarks
[group("benchmarks")]
bench *ARGS:
    #!/usr/bin/env bash
    set -euo pipefail
    benches=()
    for file in crates/*/benches/divan_*.rs; do
        [[ -e "$file" ]] || continue
        benches+=(--bench "$(basename "$file" .rs)")
    done
    if [[ ${#benches[@]} -eq 0 ]]; then
        echo "No divan_* benchmarks found under crates/*/benches/" >&2
        exit 1
    fi
    cargo bench --locked --workspace "${benches[@]}" -- {{ ARGS }}

# Run Linux gungraun instruction-count benchmarks with baseline comparison
[group("benchmarks")]
bench-ci *ARGS:
    #!/usr/bin/env bash
    set -euo pipefail
    if [[ "$(uname -s)" != "Linux" ]]; then
        echo "just bench-ci requires Linux with Valgrind and gungraun-runner" >&2
        exit 1
    fi
    benches=()
    for file in crates/*/benches/gungraun_*.rs; do
        [[ -e "$file" ]] || continue
        benches+=(--bench "$(basename "$file" .rs)")
    done
    if [[ ${#benches[@]} -eq 0 ]]; then
        echo "No gungraun_* benchmarks found under crates/*/benches/" >&2
        exit 1
    fi
    extra_args=({{ ARGS }})
    has_baseline=false
    has_limits=false
    for arg in "${extra_args[@]}"; do
        case "$arg" in
            --baseline|--baseline=*|--save-baseline|--save-baseline=*|--load-baseline|--load-baseline=*)
                has_baseline=true
                ;;
            --callgrind-limits|--callgrind-limits=*)
                has_limits=true
                ;;
        esac
    done
    if [[ "$has_baseline" == false ]]; then
        extra_args=(--baseline=main "${extra_args[@]}")
    fi
    if [[ "$has_limits" == false ]]; then
        extra_args=(--callgrind-limits=ir=5% "${extra_args[@]}")
    fi
    cargo bench --locked --workspace "${benches[@]}" -- "${extra_args[@]}"

# Run dhat heap allocation-budget tests in release mode
[group("benchmarks")]
bench-alloc *ARGS:
    cargo nextest run --locked --release --workspace --all-features --test alloc_budget --no-tests=fail {{ ARGS }}

# Build documentation, including private items
[group("checks")]
doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --all-features --document-private-items --no-deps

# Run the binary
[group("run")]
run *ARGS:
    cargo run --locked --bin sift -- {{ ARGS }}

# Build the binary
[group("build")]
build:
    cargo build --locked --workspace --all-features

# Install the binary from this checkout
[group("build")]
install:
    cargo install --path crates/sift-app --locked

# Watch the crate during development
[group("development")]
watch:
    bacon

# Show dependency updates without modifying Cargo.lock
[group("dependencies")]
outdated:
    cargo update --dry-run --verbose

# Update dependencies within Cargo.toml constraints
[group("dependencies")]
update:
    cargo update

# Audit dependencies for known advisories
[group("dependencies")]
audit:
    cargo deny --locked check advisories

# cliff.toml falls back to GITHUB_REPOSITORY for links when the branch has no upstream
# Regenerate CHANGELOG.md; pass --tag vX.Y.Z to name unreleased changes
[group("release")]
changelog *ARGS:
    origin="$(git remote get-url origin 2>/dev/null || true)"; repo="${origin#*github.com[:/]}"; repo="${repo#443/}"; \
        GITHUB_REPOSITORY="${GITHUB_REPOSITORY:-${repo%.git}}" git cliff --output CHANGELOG.md {{ ARGS }}

# Remove build artifacts
[group("maintenance")]
clean:
    cargo clean

# mise builds cargo tools outside the checkout, where rust-toolchain.toml does not apply,
# so RUSTUP_TOOLCHAIN passes the repository toolchain to them.
# Install the Rust toolchain and the tools pinned in mise.toml
[group("maintenance")]
setup:
    rustup toolchain install
    toolchain="$(rustup show active-toolchain)"; RUSTUP_TOOLCHAIN="${toolchain%% *}" mise install

[group("checks")]
layers:
    cargo xtask layers

# Regenerate sift-theme Rust and docs/design/tokens.css from tokens.toml
[group("development")]
codegen:
    cargo xtask codegen

# Fail if generated design token files are stale
[group("checks")]
codegen-check:
    cargo xtask codegen --check

[group("checks")]
deny:
    cargo deny --locked check

[group("checks")]
test-doc:
    cargo test --locked --workspace --all-features --doc

[group("checks")]
linux-deps:
    sudo apt-get update
    sudo apt-get install -y --no-install-recommends pkg-config libwayland-dev libxkbcommon-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev libxinerama-dev libxkbcommon-x11-dev libegl1-mesa-dev libudev-dev

# Container engine for the container-* recipes: podman when installed, otherwise docker
container := env("SIFT_CONTAINER", `command -v podman >/dev/null && echo podman || echo docker`)

# Keep files written to the checkout owned by the host user: podman maps it into the
# container, docker runs as its uid
container-user := if container == "podman" { "--userns=keep-id" } else { '--user "$(id -u):$(id -g)"' }
container-run := container + " run --rm " + container-user + ' --env HOME=/tmp --env CARGO_TARGET_DIR=/src/target/container --volume "' + justfile_directory() + ':/src:Z" --volume sift-cargo-registry:/usr/local/cargo/registry'

# Build the Linux test image from ci/Containerfile
[group("container")]
container-build:
    {{ container }} build --tag sift-ci --file ci/Containerfile .

# Run the smoke test and the test suite in the Linux test image with Sway and Xvfb up
[group("container")]
container-test *ARGS:
    {{ container-run }} sift-ci ci/session.sh bash -c 'ci/smoke.sh && just test "${@@Q}"' -- {{ ARGS }}

# Open a shell in the Linux test image with Sway and Xvfb up
[group("container")]
container-shell:
    {{ container-run }} --interactive --tty sift-ci ci/session.sh
