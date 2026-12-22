# Sail

[![Build](https://github.com/elsescape/sail/actions/workflows/build.yml/badge.svg)](https://github.com/elsescape/sail/actions/workflows/build.yml)

A multi-tab desktop viewer for Kubernetes clusters, in the spirit of [k9s](https://github.com/derailed/k9s) and built with [GPUI](https://gpui.rs). Anything that changes a cluster asks first, except for what you do in a shell.

[![Sail at work: the pods of a cluster, what is in trouble, and logs](docs/teaser.gif)](docs/demo.mp4)

**[▶ The whole demo](docs/demo.mp4)** (55 seconds)

## Features

- **Tabs**: each is a session with one cluster, the same or another. Drag one out for a window of its own, and back to merge them. They are there again after a restart.
- **Keyboard first**: a key for every common resource, `:` for all others, `⌘P` for every command. Or right-click a row or tab.
- **Usage at a glance**: CPU and memory of every pod and node, to sort by.
- **State beside the rows**: describe, events, and CPU and memory used against requests and limits (needs metrics-server).
- **Work below the rows**: logs, shells, YAML and its editor, and decoded secrets. Text folds and can be searched.
- **Pods inside out**: open a deployment to see its pods, and a pod to see its containers.
- **Logs and shells** of a pod or of one of its containers, in the pane below. Logs are followed until you scroll up, also after a container restarts. Those of a workload or service are of all its pods together, each line marked with its pod, and new pods join in.
- **Port forwarding** that reconnects when a pod is replaced.
- **Through a jump host**: reach a cluster through an SSH host of your `~/.ssh/config`, or any `user@host`, from the Cluster menu. Sail runs the tunnel (`ssh -D`) itself, and kubectl, helm, port forwards and the terminal go through it too. SSH has to log in with your keys or agent. A `socks5://` `proxy-url` in a kubeconfig works as well.
- **Trouble stands out**: rows are colored by health.
- **Changes**: edit YAML, and secrets as plain text; scale, restart, delete and kill, one or all that are marked; drain nodes; run cron jobs. All after a confirmation.
- **Helm releases** with `:helm`: their status, history and values, and rolling back or uninstalling them (needs `helm`); open one for its revisions, to roll back to any of them.
- **Argo CD** where it is installed: applications colored by sync and health, with what went wrong with them, to sync and refresh, several at once if marked; open one for all it manages, and an application set for its applications.

![The pods of a cluster, with the details of one](docs/images/pods.png)

| Logs | Shell in a container |
| --- | --- |
| ![The logs of a pod](docs/images/logs.png) | ![A shell in a container of a pod](docs/images/shell.png) |

| A YAML edit, before it is saved | Shortcuts |
| --- | --- |
| ![The changed lines of a deployment, to confirm before saving](docs/images/diff.png) | ![The list of all shortcuts](docs/images/shortcuts.png) |

| Argo CD applications | The revisions of a Helm release |
| --- | --- |
| ![Argo CD applications, colored by sync and health, with what went wrong](docs/images/argocd.png) | ![The revisions of a Helm release, to roll back to](docs/images/helm.png) |

![Switching to another resource](docs/images/switch.png)

## Installing

```sh
brew install --cask elsescape/tap/sail
```

Or download the disk image from [Releases](https://github.com/elsescape/sail/releases) and drag Sail to Applications. It runs on Apple silicon and Intel, and comes with a `kubectl` for those without.

Releases are signed and notarized by Apple.

Once a day Sail asks GitHub whether a newer release is out, and says so at the bottom right. To not ask, add `"check_for_updates": false` to `~/Library/Application Support/Sail/settings.json`.

## Building

You need Rust, and the Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`).

```sh
cargo run                  # open what was open last, or choose a cluster
cargo run -- dev staging   # open a tab for each context
```

To build the macOS app, run `make app` (or `make install`, or `make dist` for a disk image that runs on any Mac). `make help` lists all targets.

To try it out without a cluster of your own, start Kubernetes in [OrbStack](https://orbstack.dev) and run `make demo`. It deploys nginx, PostgreSQL, Redis, Prometheus, Grafana, a few workloads that are broken on purpose, and a Helm release with revisions to roll back to, if `helm` is installed. `make demo-argocd` installs Argo CD as well, with applications that are in sync, out of sync and broken. `make demo-clean` removes them, but not Argo CD itself. With those running, `make record` records the screenshots and the demo of this page again, as `dev/record/demo.txt` plays them.

## Using

Each tab is a session with one cluster: resources on the left, rows in the middle, and the selected object on the right.

Most keys are those of [k9s](https://k9scli.io).

| Keys | Action |
| --- | --- |
| `:` | Switch resource, such as `:po` or `:dp`; `:po kube-system` also switches namespace, `:ctx` the cluster, `:q` quits |
| `?` / `⌘/` | Every shortcut |
| `⌘P` | Every command |
| `/` | Filter rows (`!` excludes, `-l app=web` asks the cluster by labels), or find text if a pane with text is focused |
| `⏎` / `esc` or `q` | Open (a deployment's pods, a pod's containers, what an Argo CD application manages, a Helm release's revisions) / go back |
| `[` / `]` / `-` | Previous / next / last view |
| `0` / `1`–`9` | All namespaces / one that was used before; `⌘N` lists them all |
| `w` / `u` | Filter by the namespace of the row / use the selected namespace |
| `j` `k` `g` `⇧G` `⌃F` `⌃B` | Move |
| `d` / `v` | Describe / events, on the right |
| `y` | YAML, below |
| `e` | Edit the YAML, without what the cluster wrote into it; `⌘S` to save, `esc` to cancel |
| `x` | Decode a secret; `e` edits it as plain text |
| `l` / `p` | Logs / logs from before a restart; in them, `0`–`6` choose how far back, `t` adds timestamps and `w` wraps long lines |
| `s` / `a` | Open a shell in / attach to the pod or container; `` ⌃` `` switches between it and the table |
| `⇧F` / `f` | Forward ports to this computer, until the tab is closed / show those that are |
| `s` / `r` | Scale / restart a workload |
| `z` / `o` / `⇧J` | Replica sets of a deployment / node of a pod / owner |
| `c` / `u` / `r` | On a node: cordon / uncordon / drain |
| `t` / `s` | On a cron job: run it now / suspend or resume it |
| `r` / `⌃D` | On a Helm release: roll back / uninstall it; `y` shows its values |
| `s` / `r` | On an Argo CD application: sync / refresh it; `⌘P` also has a hard refresh |
| `space` / `⌃space` / `⌃\` | Mark a row / all up to this one / none; or `⌘`- and `⇧`-click. Changes apply to all that are marked |
| `⌃D` / `⌃K` | Delete the selected object / kill the selected pod |
| `⇧N` `⇧A` `⇧S` `⇧P` `⇧R` `⇧T` `⇧I` `⇧C` `⇧M` | Sort by name, age, status, namespace, readiness, restarts, IP, CPU, memory; again to reverse |
| `⌃W` / `⌃Z` | Toggle wide columns / only what is in trouble |
| `c` / `n` | Copy the name (in text, all of it) / namespace; `⌘C` copies the selected text |
| `⌃R` | Refresh |
| `⌘F` | Find text; `n` / `⇧N` for the next / previous match |
| `⇧Z` | Fold or unfold all text; click an arrow for one block |
| `⌥1`–`⌥9` | The nine most common resources |
| `m` | Maximize the focused pane, or restore it; `⌘⏎` in a shell. While one is maximized, so is the pane that takes the focus |
| `⌘B` / `⌘I` / `⌘J` | Collapse or expand the left / right / bottom pane. A collapsed one that a shortcut opens, such as `d` or `l`, collapses again when it loses the focus |
| `⌘+` / `⌘-` / `⌘0` | Zoom in / out / reset |
| `⌘T` / `⌘D` / `⌘W` | New / duplicate / close tab |
| `⌘⇧N` / `⌘⇧M` | Move the tab to a new window / to the other window |
| `⌘1`–`⌘9`, `⌃⇥` | Switch tab |

## Releasing

Every push to `main` is checked and built. Pushing a tag such as `v1.2.3` also publishes a release with a disk image of that version, and updates the cask in [the Homebrew tap](https://github.com/elsescape/homebrew-tap) unless it is a preview such as `v1.2.3-beta.1`:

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

## License

[MIT](LICENSE). The icons are from [Lucide](https://lucide.dev), see `assets/icons/LICENSE`.
