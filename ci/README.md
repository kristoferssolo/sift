# Linux test container

`ci/Containerfile` builds a Debian 13 image with the pinned Rust toolchain, the
`-dev` packages the workspace links against, headless Sway, Xvfb with openbox
and lavapipe (Mesa's software Vulkan driver). It is the Linux automated
verification level from [ADR 0012](../docs/adr/0012-verification-model.md).

| Recipe | What it does |
| --- | --- |
| `just container-build` | Builds the image as `sift-ci` |
| `just container-test` | Runs `ci/smoke.sh`, then `just test`, inside the image with both displays up; extra arguments go to `just test` |
| `just container-shell` | Opens a shell inside the image with both displays up |

The recipes use `podman` when it is installed and `docker` otherwise. Set
`SIFT_CONTAINER` to choose one. The checkout is mounted at `/src` and the
container runs as the host user, so build output lands in `target/container`
owned by you. The cargo registry lives in the `sift-cargo-registry` volume.

## Sessions

`ci/session.sh` starts the displays and then runs its command with these set:

| Variable | Value |
| --- | --- |
| `DISPLAY` | `:99`, Xvfb at 1920x1080x24 managed by openbox (EWMH) |
| `WAYLAND_DISPLAY`, `SWAYSOCK` | Headless Sway with the pixman renderer and one `HEADLESS-1` output |
| `XDG_RUNTIME_DIR` | A fresh private directory; daemon logs are in its `logs/` |

`ci/smoke.sh` checks that openbox manages the X display, that Sway exposes
layer-shell, foreign-toplevel, data-control, virtual-keyboard and
fractional-scale globals and applies `output HEADLESS-1 scale 1.5`, and that
wgpu finds the lavapipe adapter (`crates/sift-widgets/tests/lavapipe.rs`).

## ghost

ghost runs rootless Podman and needs no host packages beyond it and `just`:

```bash
just container-build
just container-test
```

Podman maps your user into the container with `--userns=keep-id`. The image is
about 2 GB; rebuilds reuse cached layers until `ci/Containerfile`,
`rust-toolchain.toml`, `mise.toml` or `mise.lock` changes.

## CI

The `container` job in `.github/workflows/ci.yml` builds the image with Docker
Buildx, caches its layers in the GitHub Actions cache and runs
`just container-test` with `SIFT_CONTAINER=docker`. The image is never pushed.
