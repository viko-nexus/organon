use serde_json::{Value, json};

use super::*;

fn call(path: &str, input: Value) -> Call {
    Call {
        path: path.into(),
        input: Some(input),
    }
}

#[test]
fn destroy_input_reads_as_zod_reads_it() {
    let parsed = destroy_input(&call(
        "workspaceCleanup.destroy",
        json!({ "json": { "workspaceId": "w", "skipTeardown": true, "extra": 1 } }),
    ));
    assert_eq!(
        parsed,
        Some(Input {
            workspace_id: "w".into(),
            delete_branch: false,
            force: false,
            teardown: Mode::Skip,
        })
    );
    let full = destroy_input(&call(
        "workspaceCleanup.destroy",
        json!({ "json": { "workspaceId": "w", "deleteBranch": true, "force": true } }),
    ))
    .expect("input");
    assert!(full.delete_branch && full.force && full.teardown == Mode::Blocking);
    // `undefined` is the default; a null or a string is refused.
    let undefined = json!({
        "json": { "workspaceId": "w", "force": null },
        "meta": { "values": { "force": ["undefined"] } },
    });
    assert!(destroy_input(&call("p", undefined)).is_some_and(|i| !i.force));
    for refused in [
        json!({ "json": { "workspaceId": "w", "force": null } }),
        json!({ "json": { "workspaceId": "w", "deleteBranch": "yes" } }),
        json!({ "json": { "workspaceId": 1 } }),
        json!({ "json": {} }),
        json!({ "json": null }),
    ] {
        assert_eq!(destroy_input(&call("p", refused)), None);
    }
}

#[test]
fn workspace_delete_forces_and_runs_teardown_best_effort() {
    let parsed = delete_input(&call("workspace.delete", json!({ "json": { "id": "w" } })));
    assert_eq!(
        parsed,
        Some(Input {
            workspace_id: "w".into(),
            delete_branch: false,
            force: true,
            teardown: Mode::BestEffort,
        })
    );
    assert_eq!(
        delete_input(&call(
            "workspace.delete",
            json!({ "json": { "workspaceId": "w" } })
        )),
        None
    );
}

#[test]
fn a_failure_carries_its_cause_as_the_error_formatter_does() {
    let Answer::Error(shape, meta) = Failure {
        code: "CONFLICT",
        message: "Deletion already in progress for this workspace".into(),
        cause: Some((
            "deleteInProgress",
            Box::new(json!({ "kind": "DELETE_IN_PROGRESS" })),
        )),
    }
    .answer("workspaceCleanup.destroy") else {
        panic!("not an error");
    };
    assert_eq!(shape["data"]["code"], "CONFLICT");
    assert_eq!(shape["data"]["httpStatus"], 409);
    assert_eq!(
        shape["data"]["deleteInProgress"],
        json!({ "kind": "DELETE_IN_PROGRESS" })
    );
    assert!(!meta.contains_key("data.deleteInProgress"));
    assert!(meta.contains_key("data.teardownFailure"));

    let Answer::Error(shape, meta) =
        Failure::internal("Failed to remove worktree at /w".into()).answer("workspace.delete")
    else {
        panic!("not an error");
    };
    assert_eq!(shape["message"], "Failed to remove worktree at /w");
    assert_eq!(shape["data"]["code"], "INTERNAL_SERVER_ERROR");
    assert!(meta.contains_key("data.deleteInProgress"));
}
