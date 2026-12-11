# Sail

A multi-tab desktop viewer for Kubernetes clusters, in the spirit of [k9s](https://github.com/derailed/k9s) and built with [GPUI](https://gpui.rs). Anything that changes a cluster asks first.

## Running

You need Rust, `kubectl` (the macOS app has one for those without), and on macOS the Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`).

```sh
cargo run                  # choose a cluster from your kubeconfig
cargo run -- dev staging   # open a tab for each context
```

To build the macOS app, run `make app` (or `make install`, or `make dist` for a disk image that runs on any Mac). `make help` lists all targets.

## Using

Each tab is a session with one cluster: resources on the left, rows in the middle, and the selected object on the right.

| Keys | Action |
| --- | --- |
| `:` | Switch resource; `:pods kube-system` also switches namespace, `:ctx` the cluster |
| `⌘P` | Command palette, which lists every shortcut |
| `1`–`9`, `g` + letter | Common resources, as shown in the explorer |
| `n` / `0` | Choose a namespace / show all |
| `/` | Filter rows |
| `⏎` / `esc` | Open (such as a deployment's pods) / go back |
| `d` / `y` | Describe / YAML |
| `l` / `f` | Show or hide logs / zoom them to fill the window |
| `⌘B` / `⌘I` | Collapse or expand the left / right pane |
| `⌘C` / `⌘A` | Copy the selected text, or the name / select all details |
| `⌘+` / `⌘-` / `⌘0` | Zoom in / out / reset |
| `x` | Decode a secret |
| `r` / `s` | Restart / scale a workload |
| `⌃D` / `⌃K` | Delete the selected object / kill the selected pod |
| `⌘R` | Refresh |
| `⌘T` / `⌘D` / `⌘W` | New / duplicate / close tab |
| `⌘1`–`⌘9`, `⌃⇥` | Switch tab |

## Code

- `src/k8s`: cluster access, independent of the UI
- `src/ui/components`: generic widgets
- `src/ui/workspace`: the window, tabs and popups
- `src/ui/session`: one tab and its panes
- `src/ui/detail`, `src/ui/logs.rs`: the right and bottom panes
- `src/ui/text_view`: text that can be selected and copied

Icons are from [Lucide](https://lucide.dev), see `assets/icons/LICENSE`.
