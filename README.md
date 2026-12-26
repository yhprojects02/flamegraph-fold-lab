# Flamegraph Fold Lab

A zero-dependency **Rust** (stdlib only, zero external crates) CPU/memory flame graph, Linux `perf script` folder, differential regression analyzer, and standalone SVG workbench.

Upload your own `.folded` stack files (`cargo flamegraph`, `inferno`, `py-spy`, `async-profiler`), raw Linux `perf script` captures, or CSV traces—optionally alongside a baseline capture—to inspect interactive zoomable flame graphs, detect allocator/mutex/syscall/regex bottlenecks, and export standalone SVGs, normalized `.folded` stacks, Markdown performance reports, and JSON telemetry.

## Interface Preview

### Desktop Workbench
![Desktop Workbench](docs/images/ui-desktop.png)

### Mobile Layout
![Mobile Layout](docs/images/ui-mobile.png)

## Architecture & Profiling Pipeline

![Architecture and Logic Flow](docs/images/logic-flow.png)

1. **Multi-Format Ingestion**: Accepts `multipart/form-data` file uploads or JSON payloads up to 10 MB, auto-detecting Folded Stacks (`frameA;frameB 42`), raw multi-line Linux `perf script` captures (reversing leaf-first frames and stripping hex offsets/module paths), and CSV stack exports.
2. **Call-Tree Trie & Differential Math**: Inserts normalized stacks into a deterministic `BTreeMap` call-tree trie, computes exact Inclusive vs. Self (Exclusive) sample shares, and—when a baseline trace is supplied—calculates per-frame `deltaPct` regressions (`+Δ%` red vs. `-Δ%` blue).
3. **Subsystem Attribution & Bottleneck Heuristics**: Classifies leaf samples across 6 systems buckets (`Memory & Alloc`, `Locks & Sync`, `Kernel & Syscall`, `Parsing & Regex`, `I/O, Net & TLS`, `Application`) and flags heap allocation thrash, mutex/futex contention, syscall overhead, hot-path regex compilation, and release regressions.
4. **Zero-Dependency Static Serving**: Embeds the HTML/CSS/ES-Module frontend via `include_str!` into a single multi-threaded Rust binary (`std::net::TcpListener`).

## Local Development

```bash
# Run all Rust unit tests
cargo test

# Start the release server locally (default port 8080)
PORT=8080 cargo run --release
```

Open `http://localhost:8080` in your browser.

## Environment Variables

Copy `.env.example` to `.env` if needed:

| Variable | Default | Description |
| --- | --- | --- |
| `PORT` | `8080` | TCP port the Rust HTTP server listens on |

## Docker & Production Deployment

Pull and run the pre-built `linux/amd64` container image from GitHub Container Registry:

```bash
docker run --rm -p 8080:8080 ghcr.io/yhprojects02/flamegraph-fold-lab:latest
```

To deploy on **Dokploy**:
1. Create an Application using the **Docker** provider with image `ghcr.io/yhprojects02/flamegraph-fold-lab:latest`.
2. Set `PORT=8080` in Environment Variables.
3. Attach your domain (for example `flamegraph-fold-lab-demo.easyflowtech.com`) forwarding to container port `8080`, then deploy and verify `GET /api/health`.
