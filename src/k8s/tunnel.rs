//! Reaching clusters through an SSH jump host: `ssh -D` runs a SOCKS5 proxy on this computer, and
//! Sail, kubectl and helm reach the API server of a context through the proxy of its host.
//!
//! One tunnel serves every context that goes through the same host. It is started when a context
//! first connects, and started again on the same port if it drops, so that connections made
//! before still work once it is back.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use anyhow::{Result, anyhow};
use tokio::{
    io::AsyncReadExt,
    net::TcpStream,
    process::{Child, Command},
    sync::watch,
};

use super::runtime::RUNTIME;

/// How long logging in to the host may take, before the cluster is said to be unreachable.
const OPEN_TIMEOUT: Duration = Duration::from_secs(30);
/// How often ssh is looked at, while it starts and while it runs.
const POLL_INTERVAL: Duration = Duration::from_millis(100);
/// How long to wait before starting a tunnel that dropped again, at most.
const MAX_BACKOFF: Duration = Duration::from_secs(30);

/// The host of each context that goes through one.
static HOSTS: RwLock<BTreeMap<String, String>> = RwLock::new(BTreeMap::new());
/// The tunnels that are running, or starting again, by host.
static TUNNELS: Mutex<Vec<Arc<Tunnel>>> = Mutex::new(Vec::new());
/// The port each host had last, to be used again.
static PORTS: Mutex<Option<HashMap<String, u16>>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sets which contexts go through which hosts, and ends the tunnels that no context needs.
pub fn set_hosts(hosts: BTreeMap<String, String>) {
    let mut tunnels = lock(&TUNNELS);
    tunnels.retain(|tunnel| {
        let needed = hosts.values().any(|host| *host == tunnel.host);
        if !needed {
            tunnel.stop();
        }
        needed
    });
    *HOSTS.write().unwrap_or_else(PoisonError::into_inner) = hosts;
}

/// The host that `context` goes through, if it goes through one.
pub fn host(context: &str) -> Option<String> {
    let hosts = HOSTS.read().unwrap_or_else(PoisonError::into_inner);
    hosts.get(context).cloned()
}

/// Ends every tunnel, which would otherwise go on after the app has quit.
pub fn stop_all() {
    for tunnel in std::mem::take(&mut *lock(&TUNNELS)) {
        tunnel.stop();
    }
}

/// The proxy that `context` is reached through, once its tunnel is up; `None` if it is reached
/// directly.
pub async fn open(context: &str) -> Result<Option<String>> {
    let Some(host) = host(context) else {
        return Ok(None);
    };
    let tunnel = tunnel_for(&host)?;
    let mut state = tunnel.state.subscribe();
    let started = state.wait_for(|state| !matches!(state, State::Starting));
    let state = tokio::time::timeout(OPEN_TIMEOUT, started)
        .await
        .map_err(|_| anyhow!("{host} did not answer over SSH in time"))?
        .map_err(|_| anyhow!("the tunnel through {host} ended"))?
        .clone();
    match state {
        State::Failed(error) => Err(anyhow!("cannot reach {host} over SSH: {error}")),
        _ => Ok(Some(tunnel.proxy())),
    }
}

/// The proxy of `context`, for kubectl and helm, if its tunnel has been started.
pub fn proxy(context: &str) -> Option<String> {
    let host = host(context)?;
    let tunnels = lock(&TUNNELS);
    let tunnel = tunnels.iter().find(|tunnel| tunnel.host == host)?;
    Some(tunnel.proxy())
}

/// The tunnel through `host`, started if there is none.
fn tunnel_for(host: &str) -> Result<Arc<Tunnel>> {
    let mut tunnels = lock(&TUNNELS);
    if let Some(tunnel) = tunnels.iter().find(|tunnel| tunnel.host == host) {
        return Ok(tunnel.clone());
    }
    let mut ports = lock(&PORTS);
    let ports = ports.get_or_insert_default();
    let port = ports
        .get(host)
        .copied()
        .filter(|port| is_free(*port))
        .map_or_else(free_port, Ok)?;
    ports.insert(host.to_string(), port);
    let tunnel = Arc::new(Tunnel {
        host: host.to_string(),
        port,
        state: watch::Sender::new(State::Starting),
        child: Mutex::new(None),
        stopped: AtomicBool::new(false),
    });
    tunnels.push(tunnel.clone());
    RUNTIME.spawn(supervise(tunnel.clone()));
    Ok(tunnel)
}

fn is_free(port: u16) -> bool {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok()
}

fn free_port() -> Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|error| anyhow!("cannot find a free port for the tunnel: {error}"))?;
    Ok(listener.local_addr()?.port())
}

/// The hosts named in the user's SSH config, to choose from, in the order they are written.
pub fn configured_hosts() -> Vec<String> {
    let Some(folder) = std::env::home_dir().map(|home| home.join(".ssh")) else {
        return Vec::new();
    };
    let mut hosts = Vec::new();
    read_hosts(&folder.join("config"), &folder, 0, &mut hosts);
    hosts
}

fn read_hosts(path: &Path, folder: &Path, depth: usize, hosts: &mut Vec<String>) {
    // Includes that include each other.
    if depth > 8 {
        return;
    }
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    for line in text.lines() {
        let line = line.trim();
        let (keyword, rest) = line
            .split_once(|it: char| it.is_whitespace() || it == '=')
            .unwrap_or((line, ""));
        let values = rest.trim_start_matches(|it: char| it.is_whitespace() || it == '=');
        let values = values.split_whitespace().map(|it| it.trim_matches('"'));
        if keyword.eq_ignore_ascii_case("host") {
            // Patterns stand for many hosts, not one to go to.
            let named = values.filter(|it| !it.contains(['*', '?', '!']));
            for host in named {
                if !hosts.iter().any(|known| known == host) {
                    hosts.push(host.to_string());
                }
            }
        } else if keyword.eq_ignore_ascii_case("include") {
            for pattern in values {
                for included in expand_include(pattern, folder) {
                    read_hosts(&included, folder, depth + 1, hosts);
                }
            }
        }
    }
}

/// The files an `Include` stands for: relative to `~/.ssh`, with `*` in its file name.
fn expand_include(pattern: &str, folder: &Path) -> Vec<PathBuf> {
    let pattern = match pattern.strip_prefix("~/") {
        Some(rest) => std::env::home_dir().unwrap_or_default().join(rest),
        None => folder.join(pattern),
    };
    let name = pattern
        .file_name()
        .map(|it| it.to_string_lossy().into_owned());
    let (Some(parent), Some(name)) = (pattern.parent(), name) else {
        return Vec::new();
    };
    if !name.contains('*') {
        return vec![pattern];
    }
    let Ok(listing) = fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut files: Vec<_> = listing
        .filter_map(|it| it.ok())
        .filter(|it| matches_wildcard(&name, &it.file_name().to_string_lossy()))
        .map(|it| it.path())
        .collect();
    files.sort();
    files
}

fn matches_wildcard(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((start, rest)) => {
            let Some(name) = name.strip_prefix(start) else {
                return false;
            };
            (0..=name.len())
                .filter(|it| name.is_char_boundary(*it))
                .any(|it| matches_wildcard(rest, &name[it..]))
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum State {
    Starting,
    Up,
    /// Why ssh could not start the tunnel, or start it again.
    Failed(String),
}

struct Tunnel {
    host: String,
    port: u16,
    state: watch::Sender<State>,
    /// The ssh that runs the tunnel, while it runs.
    child: Mutex<Option<Child>>,
    stopped: AtomicBool,
}

impl Tunnel {
    fn proxy(&self) -> String {
        format!("socks5://127.0.0.1:{}", self.port)
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        if let Some(child) = lock(&self.child).as_mut() {
            child.start_kill().ok();
        }
    }

    fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Runs ssh until it ends. Fails if it ended before the tunnel was up.
    async fn run(&self) -> Result<(), String> {
        let mut child = ssh_command(&self.host, self.port)
            .spawn()
            .map_err(|error| format!("cannot run ssh: {error}"))?;
        let mut stderr = child.stderr.take();
        let errors = tokio::spawn(async move {
            let mut text = String::new();
            if let Some(stderr) = &mut stderr {
                stderr.read_to_string(&mut text).await.ok();
            }
            text
        });
        *lock(&self.child) = Some(child);
        let mut is_up = false;
        let status = loop {
            if self.is_stopped() {
                self.stop();
            }
            let exited = lock(&self.child).as_mut().map(Child::try_wait);
            match exited {
                Some(Ok(Some(status))) => break Some(status),
                Some(Err(_)) | None => break None,
                Some(Ok(None)) => {}
            }
            // ssh listens once it has logged in.
            if !is_up
                && TcpStream::connect((Ipv4Addr::LOCALHOST, self.port))
                    .await
                    .is_ok()
            {
                is_up = true;
                self.state.send_replace(State::Up);
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        };
        lock(&self.child).take();
        if is_up {
            return Ok(());
        }
        let errors = errors.await.unwrap_or_default();
        let last = errors.lines().map(str::trim).rfind(|line| !line.is_empty());
        Err(match (last, status) {
            (Some(line), _) => line.to_string(),
            (None, Some(status)) => format!("ssh ended ({status})"),
            (None, None) => "ssh ended".to_string(),
        })
    }
}

fn ssh_command(host: &str, port: u16) -> Command {
    let mut command = Command::new("ssh");
    command
        .args(["-N", "-D", &format!("127.0.0.1:{port}")])
        // Sail cannot type a password or accept a new host key: the user's keys, agent and
        // known hosts have to do.
        .args(["-o", "BatchMode=yes"])
        .args(["-o", "ExitOnForwardFailure=yes"])
        .args(["-o", "ConnectTimeout=15"])
        // Notices a dropped connection, to start it again.
        .args([
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=3",
        ])
        .arg("--")
        .arg(host)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    command
}

/// Keeps the tunnel running until it is stopped. One that never came up is given up on, with the
/// reason; one that was up is started again, as its port may be in use by clients.
async fn supervise(tunnel: Arc<Tunnel>) {
    let mut was_up = false;
    let mut backoff = Duration::from_secs(1);
    while !tunnel.is_stopped() {
        tunnel.state.send_replace(State::Starting);
        match tunnel.run().await {
            Ok(()) => {
                was_up = true;
                backoff = Duration::from_secs(1);
            }
            Err(error) if was_up => {
                tunnel.state.send_replace(State::Failed(error));
                backoff = (backoff * 2).min(MAX_BACKOFF);
            }
            Err(error) => {
                tunnel.state.send_replace(State::Failed(error));
                break;
            }
        }
        tokio::time::sleep(backoff).await;
    }
    lock(&TUNNELS).retain(|it| !Arc::ptr_eq(it, &tunnel));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_ssh_without_asking_and_through_the_given_port() {
        let command = ssh_command("bastion", 4321);
        let args: Vec<_> = command
            .as_std()
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(&args[..3], ["-N", "-D", "127.0.0.1:4321"]);
        assert!(args.contains(&"BatchMode=yes".to_string()));
        assert_eq!(&args[args.len() - 2..], ["--", "bastion"]);
    }

    #[test]
    fn lists_the_hosts_of_the_ssh_config_and_its_includes() {
        let folder = std::env::temp_dir().join(format!("sail-ssh-{}", std::process::id()));
        fs::create_dir_all(folder.join("config.d")).unwrap();
        fs::write(
            folder.join("config"),
            "Include config.d/*.conf\n\
             Host bastion jump-1\n  User me\n\
             Host *.internal !secret\n  ProxyJump bastion\n\
             host=\"quoted\"\n",
        )
        .unwrap();
        fs::write(folder.join("config.d/work.conf"), "Host work bastion\n").unwrap();
        fs::write(folder.join("config.d/notes.txt"), "Host notes\n").unwrap();

        let mut hosts = Vec::new();
        read_hosts(&folder.join("config"), &folder, 0, &mut hosts);
        assert_eq!(hosts, ["work", "bastion", "jump-1", "quoted"]);
        assert!(matches_wildcard("a*b*c", "a-b-and-c"));
        assert!(!matches_wildcard("*.conf", "notes.txt"));
        fs::remove_dir_all(folder).unwrap();
    }

    /// One test, as the hosts are shared by the whole app.
    #[test]
    fn reaches_contexts_directly_or_says_why_ssh_could_not_log_in() {
        // `nowhere.invalid` never resolves, so ssh fails at once, without a network.
        set_hosts(BTreeMap::from([(
            "far".into(),
            "sail-test@nowhere.invalid".into(),
        )]));
        assert_eq!(host("far").as_deref(), Some("sail-test@nowhere.invalid"));
        assert_eq!(host("near"), None);
        assert_eq!(proxy("near"), None);
        assert_eq!(RUNTIME.block_on(open("near")).unwrap(), None);

        let error = RUNTIME.block_on(open("far")).unwrap_err().to_string();
        assert!(
            error.starts_with("cannot reach sail-test@nowhere.invalid over SSH: "),
            "{error}"
        );
        // Given up on, so that connecting again tries again.
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(proxy("far"), None);
        set_hosts(BTreeMap::new());
    }
}
