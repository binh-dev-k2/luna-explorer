//! Optional TortoiseGit detection and `/command:...` launcher (hidden when not installed).

use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TortoiseCmd {
    Commit,
    Pull,
    Push,
    Sync,
    Log,
    Diff,
    Revert,
    Clone,
    CreateRepo,
    SubmoduleUpdate,
}

pub const ALL_TORTOISE_CMDS: [TortoiseCmd; 10] = [
    TortoiseCmd::Commit,
    TortoiseCmd::Pull,
    TortoiseCmd::Push,
    TortoiseCmd::Sync,
    TortoiseCmd::Log,
    TortoiseCmd::Diff,
    TortoiseCmd::Revert,
    TortoiseCmd::Clone,
    TortoiseCmd::CreateRepo,
    TortoiseCmd::SubmoduleUpdate,
];

impl TortoiseCmd {
    pub fn verb(self) -> &'static str {
        match self {
            Self::Commit => "commit",
            Self::Pull => "pull",
            Self::Push => "push",
            Self::Sync => "sync",
            Self::Log => "log",
            Self::Diff => "diff",
            Self::Revert => "revert",
            Self::Clone => "clone",
            Self::CreateRepo => "repocreate",
            Self::SubmoduleUpdate => "subupdate",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Commit => "Git Commit\u{2026}",
            Self::Pull => "Git Pull\u{2026}",
            Self::Push => "Git Push\u{2026}",
            Self::Sync => "Git Sync\u{2026}",
            Self::Log => "Show log",
            Self::Diff => "Diff",
            Self::Revert => "Revert\u{2026}",
            Self::Clone => "Git Clone\u{2026}",
            Self::CreateRepo => "Create repository here",
            Self::SubmoduleUpdate => "Submodule update\u{2026}",
        }
    }
}

pub fn detect_exe() -> Option<PathBuf> {
    for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
        if let Some(root) = std::env::var_os(var) {
            let candidate = PathBuf::from(root)
                .join("TortoiseGit")
                .join("bin")
                .join("TortoiseGitProc.exe");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|d| d.join("TortoiseGitProc.exe"))
            .find(|p| p.is_file())
    })
}

pub fn command_args(cmd: TortoiseCmd, target_path: &str) -> Vec<String> {
    vec![
        format!("/command:{}", cmd.verb()),
        format!("/path:{target_path}"),
    ]
}

pub fn launch(exe: &std::path::Path, cmd: TortoiseCmd, target_path: &str) -> std::io::Result<()> {
    Command::new(exe)
        .args(command_args(cmd, target_path))
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_tortoisegit_commands() {
        assert_eq!(
            command_args(TortoiseCmd::Commit, r"D:\repo\src"),
            vec!["/command:commit", r"/path:D:\repo\src"]
        );
        assert_eq!(
            command_args(TortoiseCmd::CreateRepo, r"D:\new"),
            vec!["/command:repocreate", r"/path:D:\new"]
        );
        assert_eq!(ALL_TORTOISE_CMDS.len(), 10);
    }
}
