# Sail

[![Build](https://github.com/elsescape/sail/actions/workflows/build.yml/badge.svg)](https://github.com/elsescape/sail/actions/workflows/build.yml)

A multi-tab desktop viewer for Kubernetes clusters, in the spirit of [k9s](https://github.com/derailed/k9s) and built with [GPUI](https://gpui.rs). Anything that changes a cluster asks first, except for what you do in a shell.

![The pods of a cluster, with the details of one](docs/images/pods.png)

**[▶ Watch the demo](docs/demo.mp4)** (80 seconds)

## Features

- **Tabs**: each is a session with one cluster, the same or another.
- **Keyboard first**: a key for every common resource, `:` for all others, `⌘P` for every command.
- **State beside the rows**: describe, events, and CPU and memory used against requests and limits (needs metrics-server).
- **Work below the rows**: logs, shells, YAML and its editor, and decoded secrets. Text folds and can be searched.
- **Pods inside out**: open a deployment to see its pods, and a pod to see its containers.
- **Logs and shells** of a pod or of one of its containers, in the pane below.
- **Trouble stands out**: rows are colored by health.
- **Changes**: edit YAML, scale, restart, delete and kill, after a confirmation.

| Shell in a container | Logs |
| --- | --- |
| ![A shell in a container of a pod](docs/images/shell.png) | ![The logs of a pod](docs/images/logs.png) |

![Switching to another resource](docs/images/switch.png)

## Installing

Download the disk image from [Releases](https://github.com/elsescape/sail/releases) and drag Sail to Applications. It runs on Apple silicon and Intel, and comes with a `kubectl` for those without.

The app is not notarized by Apple, so macOS refuses to open it the first time. Allow it in System Settings → Privacy & Security → Open Anyway.

## Building

You need Rust, and the Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`).

```sh
cargo run                  # choose a cluster from your kubeconfig
cargo run -- dev staging   # open a tab for each context
```

To build the macOS app, run `make app` (or `make install`, or `make dist` for a disk image that runs on any Mac). `make help` lists all targets.

To try it out without a cluster of your own, start Kubernetes in [OrbStack](https://orbstack.dev) and run `make demo`. It deploys nginx, PostgreSQL, Redis, Prometheus, Grafana, and a few workloads that are broken on purpose. `make demo-clean` removes them.

## Using

Each tab is a session with one cluster: resources on the left, rows in the middle, and the selected object on the right.

| Keys | Action |
| --- | --- |
| `:` | Switch resource; `:pods kube-system` also switches namespace, `:ctx` the cluster |
| `⌘P` | Command palette, which lists every shortcut |
| `1`–`9`, `g` + letter | Common resources, as shown in the explorer |
| `n` / `0` | Choose a namespace / show all |
| `/` | Filter rows, or find text if the details or logs are focused |
| `⌘F` | Find text in the details or logs; `⏎` / `⇧⏎` or `⌘G` / `⇧⌘G` for the next / previous match |
| `z` | Fold or unfold all details; click an arrow for one block |
| `⏎` / `esc` | Open (a deployment's pods, a pod's containers) / go back |
| `d` / `v` | Describe / events, on the right |
| `y` | Toggle the YAML, below |
| `e` | Edit the YAML, without what the cluster wrote into it; `⌘S` to save, `esc` to cancel |
| `l` | Show or hide logs; double-click their title to fill the window |
| `s` | Open a shell in the pod or container |
| `` ⌃` `` | Switch between the table and the shell |
| `⌘B` / `⌘I` | Collapse or expand the left / right pane |
| `⌘C` / `⌘A` | Copy the selected text, or the name / select all details |
| `⌘+` / `⌘-` / `⌘0` | Zoom in / out / reset |
| `x` | Decode a secret |
| `r` / `s` | Restart / scale a workload |
| `⌃D` / `⌃K` | Delete the selected object / kill the selected pod |
| `⌘R` | Refresh |
| `⌘T` / `⌘D` / `⌘W` | New / duplicate / close tab |
| `⌘1`–`⌘9`, `⌃⇥` | Switch tab |

## Releasing

Every push to `main` is checked and built. Pushing a tag such as `v1.2.3` also publishes a release with a disk image of that version:

```sh
git tag v1.2.3 && git push origin v1.2.3
```

## Code

- `src/k8s`: cluster access, independent of the UI
- `src/ui/components`: generic widgets
- `src/ui/workspace`: the window, tabs and popups
- `src/ui/session`: one tab and its panes
- `src/ui/detail`, `src/ui/logs.rs`, `src/ui/terminal`: what the right and bottom panes show
- `src/ui/text_view`: text that can be selected and copied

Icons are from [Lucide](https://lucide.dev), see `assets/icons/LICENSE`.
