// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! `weave2-*` commands: take delivery of `weave-record/2` containers
//! (`docs/weave_record_2_import_2027-01-02.md`).
//!
//! As for version 1 the node is only the host. It supplies the lock, `<dir>/weave2/`, the clock and
//! the audit chain. An imported record is somebody's statement: it never enters memory, tasks or
//! the canonical state, grants nothing and enrols no device.
//!
//! These commands read only version 2, and the `weave-*` commands only version 1. Neither looks at
//! a container to choose, and neither tries the other verifier.
//!
//! Exit codes: 0 accepted (or already accepted) / done; 1 refused, a stored report was not
//! reproduced, or a container is not `valid` now; 2 usage, policy, limit or I/O error, nothing of
//! the container stored; 4 accepted but a fork was detected.

use std::path::Path;
use std::process::ExitCode;

use traceweave_weave_import::port::FsPort;
use traceweave_weave_import::store::accepted_meta;
use traceweave_weave_import::v2::judge::Decision;
use traceweave_weave_import::v2::policy::{self, AppliedPolicy};
use traceweave_weave_import::v2::store::Store;
use traceweave_weave_import::{intake, HYPHAWEAVE_2_REV};

use super::weave::{compare_audit, finish, Failure, NodeAudit, Output};
use super::{now_millis, Args, Node};

/// Runs a `weave2-*` command; `None` for any other command.
pub(super) fn dispatch(args: &Args) -> Option<ExitCode> {
    Some(finish(match args.command.as_str() {
        "weave2-import" => command_import(args),
        "weave2-verify" => command_verify(args),
        "weave2-list" => command_list(args),
        _ => return None,
    }))
}

fn open_store(dir: &Path) -> Result<(Node, Store<FsPort>), Failure> {
    let node = Node::open(dir)?;
    let port = FsPort::open(&dir.join("weave2"))?;
    Ok((node, Store::new(port)))
}

/// Read before the node is opened, so a refused file leaves no trace.
fn read_policy(file: &str, at: i64) -> Result<AppliedPolicy, Failure> {
    let bytes = intake::read_zip(Path::new(file), policy::MAX_POLICY_BYTES)?;
    Ok(policy::apply(&bytes, at)?)
}

/// Whether the version 1 container that a version 2 container continues is held here. Said only;
/// nothing depends on it.
fn holds_version_1(dir: &Path, digest: &str) -> bool {
    accepted_meta(digest).is_some_and(|path| dir.join("weave").join(path).is_file())
}

fn command_import(args: &Args) -> Output {
    let dir = Path::new(args.get("dir")?);
    let at = now_millis(args)?;
    let policy = read_policy(args.get("policy")?, at)?;
    let accept_earlier_time = args.flag("accept-earlier-time")?;
    let input = Path::new(args.get("in")?);
    let (mut node, mut store) = open_store(dir)?;
    let received = intake::open_whole(
        input,
        traceweave_weave_import::DEVICE_MAX_CONTAINER_BYTES,
        traceweave_weave_import::DEVICE_MAX_CONTAINER_ENTRIES,
    )?;
    let outcome = store.import(
        &mut NodeAudit { node: &mut node },
        received,
        &policy,
        accept_earlier_time,
        at,
    )?;
    let judgement = &outcome.judgement;
    let code = match judgement.decision {
        Decision::Accept if !judgement.fork_with.is_empty() => 4,
        Decision::Accept | Decision::Duplicate => 0,
        Decision::Reject(_) => 1,
    };
    let mut value = outcome.to_json();
    value["previous_v1_held_here"] = match &judgement.previous {
        Some(digest) if judgement.previous_is_v1 => holds_version_1(dir, digest).into(),
        _ => serde_json::Value::Null,
    };
    value["audit_length"] = node.state.audit.len().into();
    Ok((value, code))
}

fn command_verify(args: &Args) -> Output {
    let dir = Path::new(args.get("dir")?);
    let at = now_millis(args)?;
    let only = args.optional("manifest-digest");
    let accept_earlier_time = args.flag("accept-earlier-time")?;
    let Some(file) = args.optional("policy") else {
        if accept_earlier_time {
            return Err("--accept-earlier-time needs --policy".to_string().into());
        }
        let (mut node, mut store) = open_store(dir)?;
        let all = store.reproduce(&mut NodeAudit { node: &mut node }, only, at)?;
        let reproduced = all.iter().all(|container| container.reproduced());
        return Ok((
            serde_json::json!({
                "reproduced": reproduced,
                "containers": all.iter().map(|container| container.to_json()).collect::<Vec<_>>(),
                "verifier_rev": HYPHAWEAVE_2_REV,
                "note": "the stored runs with their stored inputs; for a judgement of today give --policy",
            }),
            u8::from(!reproduced),
        ));
    };
    let policy = read_policy(file, at)?;
    let (mut node, mut store) = open_store(dir)?;
    let judged = store.judge_now(
        &mut NodeAudit { node: &mut node },
        only,
        &policy,
        accept_earlier_time,
        at,
    )?;
    Ok((judged.to_json(), u8::from(!judged.all_valid())))
}

fn command_list(args: &Args) -> Output {
    let (mut node, mut store) = open_store(Path::new(args.get("dir")?))?;
    let recovery = store.recover(&mut NodeAudit { node: &mut node })?;
    let mut value = store.list()?;
    value["recovery"] = recovery.to_json();
    compare_audit(&node, &mut value);
    Ok((value, 0))
}
