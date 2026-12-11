//! Which logs to show.

/// How far the logs go back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LogRange {
    /// The last lines.
    #[default]
    Tail,
    /// The first lines.
    Head,
    /// Those of the last minutes.
    Minutes(u32),
}

impl LogRange {
    /// The ranges, at the positions of the keys that k9s has for them.
    pub const ALL: [Self; 7] = [
        Self::Tail,
        Self::Head,
        Self::Minutes(1),
        Self::Minutes(5),
        Self::Minutes(15),
        Self::Minutes(30),
        Self::Minutes(60),
    ];

    pub fn label(self) -> String {
        match self {
            Self::Tail => "tail".into(),
            Self::Head => "head".into(),
            Self::Minutes(60) => "1h".into(),
            Self::Minutes(minutes) => format!("{minutes}m"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LogOptions {
    pub range: LogRange,
    /// Whether to show those of the containers that ran before a restart.
    pub previous: bool,
    pub timestamps: bool,
}

impl LogOptions {
    pub(super) fn kubectl_args(self) -> Vec<String> {
        let mut args = match self.range {
            LogRange::Tail => vec!["--tail=500".into()],
            LogRange::Head => vec!["--tail=-1".into(), "--limit-bytes=200000".into()],
            LogRange::Minutes(minutes) => vec![format!("--since={minutes}m"), "--tail=5000".into()],
        };
        if self.previous {
            // Not every container of a pod has restarted.
            args.extend(["--previous".into(), "--ignore-errors".into()]);
        }
        if self.timestamps {
            args.push("--timestamps".into());
        }
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kubectl_arguments() {
        let options = LogOptions::default();
        assert_eq!(options.kubectl_args(), ["--tail=500"]);
        let options = LogOptions {
            range: LogRange::ALL[3],
            previous: true,
            timestamps: true,
        };
        assert_eq!(
            options.kubectl_args().join(" "),
            "--since=5m --tail=5000 --previous --ignore-errors --timestamps"
        );
        let labels = LogRange::ALL.map(LogRange::label);
        assert_eq!(labels, ["tail", "head", "1m", "5m", "15m", "30m", "1h"]);
    }
}
