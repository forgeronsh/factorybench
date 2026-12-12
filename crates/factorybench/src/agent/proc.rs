//! A child process under a timeout and a cancel token, stopped with its whole process group.
//!
//! The grace-then-kill stop follows `minifactory run` (forgeronsh/minifactory,
//! `crates/minifactory-cli/src/session.rs`): TERM to the group, a grace for it to end, KILL for
//! what is left. Here it is async, and the stdout is read line by line.

use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

const GRACE: Duration = Duration::from_secs(2);
const STDERR_KEEP: usize = 4000;

#[derive(Debug)]
pub struct ProcSpec<'a> {
    pub program: &'a str,
    pub args: &'a [String],
    pub cwd: &'a Path,
    pub env: &'a std::collections::BTreeMap<String, String>,
    pub stdin: Option<String>,
    pub timeout: Duration,
}

#[derive(Debug)]
pub struct ProcResult {
    /// `None` when the process was stopped.
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub cancelled: bool,
    /// The end of what it wrote on stderr.
    pub stderr_tail: String,
}

/// Runs the program and calls `on_line` for each line of stdout. Returns when it ends, when
/// the time is up or when `cancel` fires; in the last two cases the process group is stopped.
pub async fn run(
    spec: ProcSpec<'_>,
    cancel: &CancellationToken,
    mut on_line: impl FnMut(&str) + Send,
) -> Result<ProcResult> {
    let mut cmd = Command::new(spec.program);
    cmd.args(spec.args)
        .current_dir(spec.cwd)
        .envs(spec.env)
        .stdin(if spec.stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    cmd.process_group(0);
    let mut child = cmd
        .spawn()
        .with_context(|| format!("cannot start {}", spec.program))?;
    let pid = child.id();

    if let (Some(text), Some(mut stdin)) = (spec.stdin, child.stdin.take()) {
        tokio::spawn(async move {
            // The program may exit before reading everything: not an error here.
            stdin.write_all(text.as_bytes()).await.ok();
            stdin.shutdown().await.ok();
        });
    }
    let stderr = child.stderr.take();
    let stderr_task = tokio::spawn(async move {
        let mut buf = Vec::new();
        if let Some(mut s) = stderr {
            s.read_to_end(&mut buf).await.ok();
        }
        let text = String::from_utf8_lossy(&buf).into_owned();
        let skip = text.len().saturating_sub(STDERR_KEEP);
        text.get(skip..).map(str::to_owned).unwrap_or(text)
    });
    let stdout = child.stdout.take().context("no stdout")?;
    let mut lines = BufReader::new(stdout).lines();
    let deadline = tokio::time::sleep(spec.timeout);
    tokio::pin!(deadline);

    let (mut timed_out, mut cancelled) = (false, false);
    loop {
        tokio::select! {
            line = lines.next_line() => match line {
                Ok(Some(l)) => on_line(&l),
                Ok(None) | Err(_) => break,
            },
            () = &mut deadline => { timed_out = true; break; }
            () = cancel.cancelled() => { cancelled = true; break; }
        }
    }
    let exit_code = if timed_out || cancelled {
        stop_group(&mut child, pid).await;
        None
    } else {
        child.wait().await.ok().and_then(|s| s.code())
    };
    let stderr_tail = stderr_task.await.unwrap_or_default();
    Ok(ProcResult {
        exit_code,
        timed_out,
        cancelled,
        stderr_tail,
    })
}

#[cfg(unix)]
async fn stop_group(child: &mut tokio::process::Child, pid: Option<u32>) {
    use rustix::io::Errno;
    use rustix::process::{Pid, Signal, kill_process_group, test_kill_process_group};
    let group = pid
        .and_then(|p| i32::try_from(p).ok())
        .and_then(Pid::from_raw);
    let Some(group) = group else {
        child.kill().await.ok();
        return;
    };
    // Gone already is fine.
    kill_process_group(group, Signal::TERM).ok();
    let start = tokio::time::Instant::now();
    while start.elapsed() < GRACE {
        child.try_wait().ok();
        match test_kill_process_group(group) {
            Err(Errno::SRCH) => break,
            _ => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    }
    kill_process_group(group, Signal::KILL).ok();
    child.wait().await.ok();
}

#[cfg(not(unix))]
async fn stop_group(child: &mut tokio::process::Child, _pid: Option<u32>) {
    child.kill().await.ok();
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn spec<'a>(
        args: &'a [String],
        env: &'a BTreeMap<String, String>,
        t: u64,
        stdin: Option<&str>,
    ) -> ProcSpec<'a> {
        ProcSpec {
            program: "sh",
            args,
            cwd: Path::new("/tmp"),
            env,
            stdin: stdin.map(str::to_owned),
            timeout: Duration::from_secs(t),
        }
    }

    #[tokio::test]
    async fn reads_lines_and_exit_code() {
        let env = BTreeMap::new();
        let args = [
            "-c".to_owned(),
            "echo a; echo b; echo oops >&2; exit 3".to_owned(),
        ];
        let mut got = Vec::new();
        let r = run(
            spec(&args, &env, 10, None),
            &CancellationToken::new(),
            |l| got.push(l.to_owned()),
        )
        .await
        .unwrap();
        assert_eq!(got, ["a", "b"]);
        assert_eq!(r.exit_code, Some(3));
        assert!(r.stderr_tail.contains("oops"));
    }

    #[tokio::test]
    async fn feeds_stdin() {
        let env = BTreeMap::new();
        let args = ["-c".to_owned(), "cat".to_owned()];
        let mut got = Vec::new();
        run(
            spec(&args, &env, 10, Some("hello")),
            &CancellationToken::new(),
            |l| got.push(l.to_owned()),
        )
        .await
        .unwrap();
        assert_eq!(got, ["hello"]);
    }

    #[tokio::test]
    async fn times_out_and_kills_children() {
        let env = BTreeMap::new();
        let args = ["-c".to_owned(), "sleep 30 & sleep 30".to_owned()];
        let started = std::time::Instant::now();
        let r = run(
            spec(&args, &env, 1, None),
            &CancellationToken::new(),
            |_| {},
        )
        .await
        .unwrap();
        assert!(r.timed_out);
        assert!(started.elapsed() < Duration::from_secs(8));
    }

    #[tokio::test]
    async fn cancels() {
        let env = BTreeMap::new();
        let args = ["-c".to_owned(), "sleep 30".to_owned()];
        let token = CancellationToken::new();
        let t2 = token.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            t2.cancel();
        });
        let r = run(spec(&args, &env, 20, None), &token, |_| {})
            .await
            .unwrap();
        assert!(r.cancelled);
    }

    #[tokio::test]
    async fn missing_program_is_an_error() {
        let env = BTreeMap::new();
        let mut s = spec(&[], &env, 5, None);
        s.program = "definitely-not-a-program-xyz";
        assert!(run(s, &CancellationToken::new(), |_| {}).await.is_err());
    }
}
