//! Engine-adapter boundary.
//!
//! The frozen contract (`docs/contract-m1.md` §5): an adapter receives, on
//! stdin, exactly the fixture's `diagram` and `run` blocks —
//! `{ "diagram": <diagram>, "run": { "mode", "seed", "steps" } }` — and never
//! `expect`; it emits, on stdout,
//! `{ "series": { "<nodeId>": number[] }, "endConditionId"?: string }` keyed by
//! exactly the diagram's `showInChart` nodes. Unterminated runs carry the `N + 1`
//! step-0-baseline entries; end-conditioned runs may stop early after recording
//! the terminating step.
//!
//! Both transports — an external subprocess (so an engine in any language can be
//! tested) and an in-process Rust adapter — share **one** serde-defined
//! [`AdapterInput`] / [`AdapterOutput`] pair, so they cannot drift.

// Several items here are consumed by the reference adapter (sim-spec-zkg) and
// the `conform` command (sim-spec-kkq); allow them to be unused until then.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::fixture::Run;

/// What an adapter is given: the fixture's `diagram` and `run`, verbatim. The
/// adapter never receives `expect`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterInput {
    pub diagram: Value,
    pub run: Run,
}

/// What an adapter returns: the per-step value series, keyed by exactly the
/// diagram's `showInChart` nodes, and the optional endCondition id that
/// terminated a quick run.
///
/// Note for `conform` (sim-spec-kkq): the exact, key-set-strict diff bridges
/// this `i64` output against fixture values stored as `serde_json::Value`.
/// Bridge by lifting each output `i64` with `serde_json::Value::from(i64)` and
/// comparing `Value`s, **or** by reading each expect value with
/// `Value::as_i64()` and comparing `i64`s — do not compare a
/// `serde_json::Number` across kinds (it derives equality on its internal
/// variant, so `0i64` vs `0.0` vs a `NegInt(0)` would spuriously differ).
/// Key-set equality is a direct `BTreeMap` key comparison.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdapterOutput {
    pub series: BTreeMap<String, Vec<i64>>,
    #[serde(rename = "endConditionId", skip_serializing_if = "Option::is_none")]
    pub end_condition_id: Option<String>,
}

/// An engine adapter: maps an [`AdapterInput`] to an [`AdapterOutput`].
/// Object-safe so `conform` can hold a `Box<dyn Adapter>` for either transport.
pub trait Adapter {
    fn run(&self, input: &AdapterInput) -> Result<AdapterOutput, AdapterError>;
}

/// Failure modes of driving an adapter.
#[derive(Debug)]
pub enum AdapterError {
    /// The adapter process could not be started.
    Spawn(String),
    /// An I/O error talking to the adapter (writing stdin / reading stdout).
    Io(String),
    /// The adapter ran but violated the protocol (non-zero exit, or output that
    /// is not a valid `{ "series": ... }` document).
    Protocol(String),
}

impl std::fmt::Display for AdapterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AdapterError::Spawn(m) => write!(f, "adapter spawn error: {m}"),
            AdapterError::Io(m) => write!(f, "adapter I/O error: {m}"),
            AdapterError::Protocol(m) => write!(f, "adapter protocol error: {m}"),
        }
    }
}

impl std::error::Error for AdapterError {}

/// Drives an external engine over the subprocess JSON boundary. The engine
/// command is a whitespace-separated program + args (e.g. `python adapter.py`);
/// the input JSON is written to its stdin and the output JSON read from stdout.
pub struct SubprocessAdapter {
    command: String,
}

impl SubprocessAdapter {
    pub fn new(command: impl Into<String>) -> Self {
        Self {
            command: command.into(),
        }
    }
}

impl Adapter for SubprocessAdapter {
    fn run(&self, input: &AdapterInput) -> Result<AdapterOutput, AdapterError> {
        let payload = serde_json::to_vec(input)
            .map_err(|e| AdapterError::Protocol(format!("serialize adapter input: {e}")))?;

        let mut parts = self.command.split_whitespace();
        let program = parts
            .next()
            .ok_or_else(|| AdapterError::Spawn("empty engine command".to_string()))?;
        let args: Vec<&str> = parts.collect();

        let mut child = Command::new(program)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| AdapterError::Spawn(format!("spawn '{program}': {e}")))?;

        // Write the input and close stdin (drop the handle) so the adapter sees
        // EOF, then `wait_with_output` (which drains stdout+stderr concurrently).
        // This is deadlock-free as long as the serialized input fits in the OS
        // pipe buffer (~16-64 KiB) — true for every M1 diagram (one source, one
        // pool, one connection). `diagram` is an arbitrary Value, so a much
        // larger future diagram could fill the pipe before the child drains it
        // and the adapter also blocks on stdout; if that ever matters, move the
        // stdin write to a dedicated thread.
        {
            let mut stdin = child
                .stdin
                .take()
                .ok_or_else(|| AdapterError::Io("adapter stdin unavailable".to_string()))?;
            stdin
                .write_all(&payload)
                .map_err(|e| AdapterError::Io(format!("write adapter stdin: {e}")))?;
        }

        let output = child
            .wait_with_output()
            .map_err(|e| AdapterError::Io(format!("wait for adapter: {e}")))?;

        if !output.status.success() {
            return Err(AdapterError::Protocol(format!(
                "adapter exited with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            )));
        }

        serde_json::from_slice(&output.stdout)
            .map_err(|e| AdapterError::Protocol(format!("parse adapter stdout: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_input() -> AdapterInput {
        let diagram = serde_json::json!({
            "version": 1,
            "nodes": [
                { "id": "src", "type": "source", "activationMode": "automatic" },
                { "id": "pool", "type": "pool", "showInChart": true, "resources": { "default": 0 } }
            ],
            "connections": [
                { "id": "c1", "kind": "resource", "originId": "src", "targetId": "pool", "label": "1" }
            ]
        });
        AdapterInput {
            diagram,
            run: Run {
                mode: "quick".to_string(),
                seed: 0,
                steps: 5,
                iterations: None,
            },
        }
    }

    #[test]
    fn adapter_input_round_trips_and_omits_expect() {
        let input = sample_input();
        let json = serde_json::to_value(&input).unwrap();
        // The serialized input carries diagram + run, and never `expect`.
        assert!(json.get("diagram").is_some());
        assert_eq!(json["run"]["mode"], "quick");
        assert_eq!(json["run"]["steps"], 5);
        assert!(json["run"].get("iterations").is_none());
        assert!(json.get("expect").is_none());
        let back: AdapterInput = serde_json::from_value(json).unwrap();
        assert_eq!(back.run.steps, 5);
    }

    #[test]
    fn adapter_output_round_trips() {
        let out = AdapterOutput {
            series: BTreeMap::from([("pool".to_string(), vec![0, 1, 2, 3, 4, 5])]),
            end_condition_id: None,
        };
        let json = serde_json::to_string(&out).unwrap();
        let back: AdapterOutput = serde_json::from_str(&json).unwrap();
        assert_eq!(out, back);
    }

    #[test]
    fn adapter_output_rejects_unknown_keys() {
        let bad = r#"{ "series": { "pool": [0] }, "extra": true }"#;
        assert!(serde_json::from_str::<AdapterOutput>(bad).is_err());
    }

    /// A trivial in-process adapter exercises the trait via a `dyn Adapter`.
    struct ConstantAdapter(AdapterOutput);
    impl Adapter for ConstantAdapter {
        fn run(&self, _input: &AdapterInput) -> Result<AdapterOutput, AdapterError> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn in_process_trait_via_dyn() {
        let expected = AdapterOutput {
            series: BTreeMap::from([("pool".to_string(), vec![0, 1, 2, 3, 4, 5])]),
            end_condition_id: None,
        };
        let adapter: Box<dyn Adapter> = Box::new(ConstantAdapter(expected.clone()));
        let got = adapter.run(&sample_input()).unwrap();
        assert_eq!(got, expected);
    }

    /// Real subprocess round trip: a temp script reads & discards stdin and emits
    /// a fixed `{ "series": ... }` — proving the spawn/write/read/parse path and
    /// that the trait + subprocess share one output type. Unix-only (uses a shell
    /// script + executable bit).
    #[cfg(unix)]
    #[test]
    fn subprocess_round_trip() {
        use std::os::unix::fs::PermissionsExt;

        let dir = std::env::temp_dir();
        let path = dir.join(format!("sim-conform-adapter-{}.sh", std::process::id()));
        std::fs::write(
            &path,
            "#!/bin/sh\ncat >/dev/null\nprintf '{\"series\":{\"pool\":[0,1,2,3,4,5]}}'\n",
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();

        let adapter = SubprocessAdapter::new(path.to_string_lossy().to_string());
        let out = adapter.run(&sample_input()).unwrap();
        assert_eq!(out.series["pool"], vec![0, 1, 2, 3, 4, 5]);

        let _ = std::fs::remove_file(&path);
    }

    #[cfg(unix)]
    #[test]
    fn subprocess_nonzero_exit_is_protocol_error() {
        let adapter = SubprocessAdapter::new("false".to_string());
        match adapter.run(&sample_input()) {
            Err(AdapterError::Protocol(_)) => {}
            other => panic!("expected Protocol error, got {other:?}"),
        }
    }

    #[test]
    fn missing_program_is_spawn_error() {
        let adapter = SubprocessAdapter::new("definitely-not-a-real-program-xyz".to_string());
        match adapter.run(&sample_input()) {
            Err(AdapterError::Spawn(_)) => {}
            other => panic!("expected Spawn error, got {other:?}"),
        }
    }
}
