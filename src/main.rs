#![forbid(unsafe_code)]
mod fixture;
mod layout;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use fixture::{FileCase, resolve};
use layout::{AREAS, Platform};
use serde::Serialize;
use std::{
    collections::BTreeSet,
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::Duration,
};
use wait_timeout::ChildExt;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Compare storage layouts and optionally execute a fixture migration.
    Check(Check),
}

#[derive(clap::Args)]
struct Check {
    /// Old config: Git revision, file:PATH or previous (highest earlier stable tag).
    #[arg(long)]
    from: String,
    /// Git revision, WORKTREE, or file:PATH to the new config.
    #[arg(long, default_value = "WORKTREE")]
    to: String,
    /// Repository-relative config path for Git revisions (run from repository root).
    #[arg(long, default_value = "src-tauri/tauri.conf.json")]
    config: String,
    /// Default desktop layout to model. Omit to test all three.
    #[arg(long, value_enum)]
    platform: Option<Platform>,
    /// Directory with files/ and optional checks.json.
    #[arg(long)]
    scenario: Option<PathBuf>,
    /// Run the adapter a second time on the same state and recheck expectations.
    #[arg(long, requires = "adapter")]
    repeat: bool,
    /// Time limit in seconds per adapter invocation.
    #[arg(long,default_value_t=30,value_parser=clap::value_parser!(u64).range(1..=86400))]
    timeout: u64,
    /// Write a machine-readable report to stdout.
    #[arg(long)]
    json: bool,
    /// Trusted migration adapter and arguments after --. Runs with your permissions.
    #[arg(last=true,requires="scenario",num_args=1..)]
    adapter: Vec<OsString>,
}

#[derive(Serialize)]
struct Finding {
    platform: Platform,
    step: String,
    subject: String,
    passed: bool,
    message: String,
}
type Report = Vec<Finding>;

fn adapter(opts: &Check, home: &Path, platform: Platform, ids: [&str; 2], pass: u8) -> Result<()> {
    let mut cmd = Command::new(&opts.adapter[0]);
    cmd.args(&opts.adapter[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .env("AFTERSHIFT_HOME", home)
        .env("AFTERSHIFT_PLATFORM", platform.name())
        .env("AFTERSHIFT_PASS", pass.to_string());
    for (label, id) in ["OLD", "NEW"].into_iter().zip(ids) {
        cmd.env(format!("AFTERSHIFT_{label}_ID"), id);
        for (area, path) in AREAS.into_iter().zip(platform.paths(id)) {
            cmd.env(
                format!("AFTERSHIFT_{label}_{}", area.to_uppercase()),
                home.join(path),
            );
        }
    }
    let mut child = cmd.spawn().context("cannot start migration adapter")?;
    if let Some(status) = child.wait_timeout(Duration::from_secs(opts.timeout))? {
        ensure!(status.success(), "adapter returned {status}");
    } else {
        let _ = child.kill();
        child.wait()?;
        anyhow::bail!("adapter exceeded {}s timeout", opts.timeout);
    }
    Ok(())
}

fn run_platform(
    opts: &Check,
    platform: Platform,
    ids: [&str; 2],
    cases: &[FileCase],
    report: &mut Report,
) -> Result<()> {
    let [old, new] = ids.map(|id| platform.paths(id));
    if cases.is_empty() {
        let display = |p: &Path| p.to_string_lossy().replace('\\', "/");
        for (i, area) in AREAS.iter().enumerate() {
            let passed = old[i] == new[i];
            report.push(Finding {
                platform,
                step: "layout".into(),
                subject: area.to_string(),
                passed,
                message: if passed {
                    format!("unchanged: {}", display(&new[i]))
                } else {
                    format!(
                        "{} -> {} (migration unverified)",
                        display(&old[i]),
                        display(&new[i])
                    )
                },
            });
        }
        return Ok(());
    }
    let temp = tempfile::Builder::new().prefix("aftershift-").tempdir()?;
    let home = temp.path();
    let mut targets = BTreeSet::new();
    for case in cases {
        let target = resolve(&new, &case.target);
        let mut key = target.to_string_lossy().into_owned();
        if !matches!(platform, Platform::Linux) || cfg!(windows) {
            key.make_ascii_lowercase()
        }
        ensure!(
            targets.insert(key),
            "colliding destinations on {}: {}",
            platform.name(),
            case.target
        );
        case.seed(&home.join(resolve(&old, &case.source)))?;
    }
    for pass in 1..=if opts.repeat { 2 } else { 1 } {
        let step = format!("pass {pass}");
        if !opts.adapter.is_empty() {
            let result = adapter(opts, home, platform, ids, pass);
            let passed = result.is_ok();
            report.push(Finding {
                platform,
                step: step.clone(),
                subject: "migration".into(),
                passed,
                message: result
                    .err()
                    .map_or_else(|| "completed".into(), |e| format!("{e:#}")),
            });
            if !passed {
                break;
            }
        }
        let mut failed = false;
        for case in cases {
            let checked = case.verify(home, &resolve(&new, &case.target));
            failed |= checked.is_err();
            let subject = if case.source == case.target {
                case.source.clone()
            } else {
                format!("{} -> {}", case.source, case.target)
            };
            report.push(Finding {
                platform,
                step: step.clone(),
                subject,
                passed: checked.is_ok(),
                message: checked
                    .err()
                    .map_or_else(|| "verified".into(), |e| format!("{e:#}")),
            });
        }
        if failed {
            break;
        }
    }
    temp.close().context("cleaning up fixture")?;
    Ok(())
}

fn run(opts: Check) -> Result<bool> {
    let baseline = if opts.from == "previous" {
        layout::previous(&opts.to)?
    } else {
        opts.from.clone()
    };
    let old = layout::identifier(&baseline, &opts.config)?;
    let new = layout::identifier(&opts.to, &opts.config)?;
    let cases = opts
        .scenario
        .as_deref()
        .map(fixture::load)
        .transpose()?
        .unwrap_or_default();
    let mut report = Vec::new();
    for platform in opts.platform.map_or_else(
        || vec![Platform::Windows, Platform::Macos, Platform::Linux],
        |p| vec![p],
    ) {
        run_platform(&opts, platform, [&old, &new], &cases, &mut report)
            .with_context(|| format!("{} fixture", platform.name()))?;
    }
    let failed = report.iter().filter(|r| !r.passed).count();
    let mode = if cases.is_empty() {
        "layout only"
    } else {
        "fixture"
    };
    if opts.json {
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({"baseline":baseline,"target":opts.to,"from":old,"to":new,"mode":mode,"failed":failed,"checks":report})
            )?
        );
    } else {
        println!("Baseline: {baseline} -> {}", opts.to);
        println!("Aftershift | {old} -> {new} | {mode}");
        for r in &report {
            println!(
                "{} {:7} {} | {} | {}",
                if r.passed { "PASS" } else { "FAIL" },
                r.platform.name(),
                r.step,
                r.subject,
                r.message
            );
        }
        println!("{} checks, {failed} failed", report.len());
        if failed > 0 && cases.is_empty() {
            println!(
                "Supply --scenario DIR and a trusted migration adapter after -- to verify the move."
            );
        }
    }
    Ok(failed == 0)
}

fn main() -> ExitCode {
    let Action::Check(opts) = Cli::parse().command;
    match run(opts) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("aftershift: {e:#}");
            ExitCode::from(2)
        }
    }
}
