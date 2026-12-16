//! Standalone native test process used only with isolated Core instances.
use serde_json::{Value, json};
use std::io::{self, Read, Write};

fn read() -> Option<Value> {
    let mut input = io::stdin().lock();
    let mut len = [0u8; 4];
    input.read_exact(&mut len).ok()?;
    let len = u32::from_le_bytes(len) as usize;
    assert!((1..=1024 * 1024).contains(&len));
    let mut body = vec![0; len];
    input.read_exact(&mut body).ok()?;
    serde_json::from_slice(&body).ok()
}

fn send(value: Value) {
    let body = serde_json::to_vec(&value).expect("serialize response");
    let mut output = io::stdout().lock();
    output
        .write_all(&(body.len() as u32).to_le_bytes())
        .expect("write frame length");
    output.write_all(&body).expect("write frame body");
    output.flush().expect("flush response");
}

fn callback(method: &str, params: Value) -> Result<Value, Value> {
    send(json!({"id":"fixture-request","method":method,"params":params}));
    let reply = read().expect("receive callback reply");
    if reply["method"] == "shutdown" {
        std::process::exit(0)
    }
    assert_eq!(reply["id"], "fixture-request");
    if let Some(err) = reply.get("error") {
        Err(err.clone())
    } else {
        Ok(reply["result"].clone())
    }
}

fn invoke(p: &Value) -> Result<Value, Value> {
    let a = &p["arguments"];
    let name = p["handler"].as_str().expect("handler name");
    let access = |method: &str, params: Value, step: Option<&str>| {
        let mut input = json!({"method":method,"params":params,"callId":p["callId"]});
        if let Some(step) = step {
            input["stepId"] = json!(step);
        }
        callback("core.request", input)
    };
    match name {
        "echo" => {
            let report = json!({"callId":p["callId"],"executionId":p["executionId"],"eventId":p["callId"],
                "action":"echo","step":"processed","outcome":"succeeded","details":"Test message processed"});
            assert_eq!(
                callback("activity.report", report.clone())?["accepted"],
                true
            );
            assert_eq!(callback("activity.report", report)?["accepted"], false);
            if p["kind"] == "cli" {
                Ok(json!({"cli":a["text"]}))
            } else {
                Ok(json!({"text":a["text"]}))
            }
        }
        "job" => {
            let id = p["callId"].clone();
            let job = callback("task.start", json!({"taskId":id,"callId":id}))?;
            assert_eq!(
                callback("task.progress", json!({"taskId":id,"value":0.75}))?["cancelRequested"],
                false
            );
            let op = access(
                "operations.get",
                json!({"operationId":job["operationId"]}),
                None,
            )?;
            assert_eq!(op["result"]["progress"], 75);
            callback("task.complete", json!({"taskId":id,"outcome":"succeeded"}))?;
            Ok(job)
        }
        "projects" => access("projects.list", json!({}), None),
        "project" => {
            let mut result = access("projects.get", json!({"projectId":a["project_id"]}), None)?;
            result["project"]
                .as_object_mut()
                .expect("project object")
                .remove("rootPath");
            Ok(result)
        }
        "operation" => access(
            "operations.get",
            json!({"operationId":a["operation_id"]}),
            None,
        ),
        "plan_remove" => access(
            "packages.planRemove",
            json!({"projectId":a["project_id"],"packageId":a["package_id"],
                "expectedContentRevision":a["expected_revision"]}),
            None,
        ),
        "crash" => std::process::exit(7),
        "apply" | "apply_twice" | "apply_pair" | "bad_after_apply" | "crash_after_apply" => {
            let run = |id: &Value, step: &str| {
                access("packages.applyPlan", json!({"planId":id}), Some(step))
            };
            let first = run(&a["plan_id"], "first")?;
            match name {
                "apply_twice" => {
                    let repeated = run(&a["plan_id"], "first")?;
                    assert_eq!(repeated["operationId"], first["operationId"]);
                    assert_eq!(repeated["replayed"], true);
                }
                "apply_pair" => {
                    let second = run(&a["second_plan_id"], "second")?;
                    assert_ne!(second["operationId"], first["operationId"]);
                    assert_eq!(
                        run(&a["second_plan_id"], "first").expect_err("conflicting step")["code"],
                        "idempotency_conflict"
                    );
                }
                "bad_after_apply" => return Ok(json!("invalid output")),
                "crash_after_apply" => std::process::exit(8),
                _ => {}
            }
            Ok(first)
        }
        _ => Err(json!({"code":"invalid_input"})),
    }
}

fn main() {
    while let Some(request) = read() {
        let result = match request["method"].as_str() {
            Some("hello") => Ok(request["params"].clone()),
            Some("shutdown") => return,
            Some("entry.invoke")
                if request["params"]["handler"] == "echo"
                    && request["params"]["arguments"]["text"] == "deferred-task" =>
            {
                let id = request["params"]["callId"].clone();
                let task =
                    callback("task.start", json!({"callId":id,"taskId":id})).expect("start task");
                for value in [
                    json!({"childId":1,"title":"Read","weight":3}),
                    json!({"childId":2,"title":"Write","weight":1}),
                    json!({"childId":2,"value":1}),
                    json!({"childId":1,"value":{"completed":1,"unit":"files"}}),
                    json!({"childId":1,"value":{"completed":2,"total":5,"unit":"files"}}),
                ] {
                    let reply = callback("task.progress", json!({"taskId":id,"value":value}))
                        .expect("register and report child work");
                    assert_eq!(reply["cancelRequested"], false);
                }
                send(json!({"id":request["id"],"result":task}));
                std::thread::sleep(std::time::Duration::from_secs(4));
                callback(
                    "task.progress",
                    json!({"taskId":id,"value":{
                        "childId":1,"value":{"completed":5,"total":5,"unit":"files"}
                    }}),
                )
                .expect("finish remaining work");
                callback("task.complete", json!({"taskId":id,"outcome":"succeeded"}))
                    .expect("complete task");
                continue;
            }
            Some("entry.invoke") => invoke(&request["params"]),
            _ => continue,
        };
        match result {
            Ok(value) => send(json!({"id":request["id"],"result":value})),
            Err(error) => send(json!({"id":request["id"],"error":error})),
        }
    }
}

#[test]
fn rejects_unknown_handler_without_calling_core() {
    assert_eq!(
        invoke(&json!({"handler":"unknown"})),
        Err(json!({"code":"invalid_input"}))
    );
}
