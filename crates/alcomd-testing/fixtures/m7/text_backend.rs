//! Test-only text rows shared by native page, command and tool calls.
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    path::Path,
};

const PAGE: usize = 25;
const MAX_FRAME: usize = 1024 * 1024;

fn lines(path: &str, offset: usize) -> Option<Value> {
    let path = Path::new(path);
    if !path.is_absolute() || !path.is_file() {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(8193)
        .read_to_string(&mut text)
        .ok()?;
    if text.len() > 8192 {
        return None;
    }
    let rows: Vec<_> = text
        .lines()
        .enumerate()
        .map(|(i, line)| json!({"number":i+1,"text":line,"bytes":line.len()}))
        .collect();
    if offset >= rows.len() {
        return None;
    }
    let end = (offset + PAGE).min(rows.len());
    Some(
        json!({"lines":&rows[offset..end],"total":rows.len(),"offset":offset,"hasMore":end<rows.len()}),
    )
}

#[derive(Default)]
struct Session {
    path: String,
    offset: usize,
}
impl Session {
    fn render(&mut self, p: &Value) -> Value {
        let (title, choose, open, number, text, bytes, error, description) =
            match p["locale"].as_str().unwrap_or("en").split('-').next() {
                Some("zh") => (
                    "行数",
                    "文本文件",
                    "读取",
                    "行号",
                    "文本",
                    "字节",
                    "无法读取文本文件。",
                    "只读取测试文本。",
                ),
                Some("ja") => (
                    "行数",
                    "テキストファイル",
                    "読み込む",
                    "行番号",
                    "テキスト",
                    "バイト",
                    "ファイルを読み込めません。",
                    "テスト用のテキストを表示します。",
                ),
                _ => (
                    "Lines",
                    "Text file",
                    "Read",
                    "Line",
                    "Text",
                    "Bytes",
                    "Cannot read text file.",
                    "Shows test lines.",
                ),
            };
        if p["pageId"] == "about" {
            return json!({"nodes":[{"id":"summary","type":"text","text":description},{"type":"button","id":"task","label":"Test task","action":"task"},{"type":"button","id":"crash","label":"Interrupt test task","action":"crash"},{"type":"button","id":"invalid","label":"Invalid result","action":"invalid"}]});
        }
        match p["action"].as_str() {
            Some("read") => {
                self.path = p["values"]["path"].as_str().unwrap_or_default().to_owned();
                self.offset = 0;
            }
            Some("previous") => self.offset = self.offset.saturating_sub(PAGE),
            Some("next") => self.offset = self.offset.saturating_add(PAGE),
            _ => {}
        }
        let mut nodes = vec![
            json!({"type":"form","id":"source","children":[{"type":"file","id":"path","label":choose,"value":self.path,"extensions":["txt"]},{"type":"button","id":"read","label":open,"action":"read"},{"type":"button","id":"wait","label":"Wait on shutdown","action":"wait"}]}),
        ];
        if !self.path.is_empty() {
            if let Some(result) = lines(&self.path, self.offset) {
                let rows: Vec<_> = result["lines"]
                    .as_array()
                    .expect("array")
                    .iter()
                    .map(|v| json!([v["number"].to_string(), v["text"], v["bytes"].to_string()]))
                    .collect();
                nodes.push(json!({"type":"detail","id":"count","label":title,"value":format!("{}–{} / {}",self.offset+1,self.offset+rows.len(),result["total"])}));
                let mut table =
                    json!({"type":"table","id":"lines","columns":[number,text,bytes],"rows":rows});
                if self.offset > 0 {
                    table["previousAction"] = json!("previous")
                }
                if result["hasMore"] == true {
                    table["nextAction"] = json!("next")
                }
                nodes.push(table);
            } else {
                nodes.push(json!({"type":"error","id":"read_error","text":error}));
            }
        }
        json!({"nodes":nodes})
    }
}
fn send(out: &mut impl Write, response: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(response)?;
    out.write_all(&(bytes.len() as u32).to_le_bytes())?;
    out.write_all(&bytes)?;
    out.flush()
}
fn receive(input: &mut impl Read) -> io::Result<Value> {
    let mut size = [0; 4];
    input.read_exact(&mut size)?;
    let n = u32::from_le_bytes(size) as usize;
    if !(1..=MAX_FRAME).contains(&n) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut data = vec![0; n];
    input.read_exact(&mut data)?;
    Ok(serde_json::from_slice(&data)?)
}
fn check_report_replay(input: &mut impl Read, out: &mut impl Write) -> io::Result<()> {
    let mut report = |params: &Value| -> io::Result<Value> {
        send(
            out,
            &json!({"id":"report","method":"activity.report","params":params}),
        )?;
        receive(input)
    };
    let mut event = json!({"eventId":"begin","action":"test","step":"check","outcome":"started"});
    let start = report(&event)?;
    assert_eq!(start["result"]["accepted"], true);
    event["executionId"] = start["result"]["executionId"].clone();
    event["eventId"] = json!("finish");
    event["outcome"] = json!("succeeded");
    assert_eq!(report(&event)?["result"]["accepted"], true);
    let replay = report(&event)?;
    assert_eq!(replay["result"]["accepted"], false);
    assert_eq!(replay["result"]["executionId"], event["executionId"]);
    event["outcome"] = json!("failed");
    assert_eq!(report(&event)?["error"]["code"], "idempotency_conflict");
    event["eventId"] = json!("extra");
    assert_eq!(report(&event)?["error"]["code"], "extension_instance_stale");

    // Stay below the independent 60-event-per-second log limit.
    let mut start = json!({"eventId":"slot","action":"test","step":"capacity","outcome":"started"});
    let mut last = Value::Null;
    for i in 0..128 {
        if i == 45 || i == 90 {
            std::thread::sleep(std::time::Duration::from_millis(1050));
        }
        start["eventId"] = json!(format!("slot_{i}"));
        last = report(&start)?["result"].clone();
        assert_eq!(last["accepted"], true);
    }
    let duplicate = report(&start)?;
    assert_eq!(duplicate["result"]["accepted"], false);
    assert_eq!(duplicate["result"]["executionId"], last["executionId"]);
    start["eventId"] = json!("overflow");
    assert_eq!(report(&start)?["error"]["code"], "resource_limit");
    event["executionId"] = last["executionId"].clone();
    event["eventId"] = json!("free_slot");
    assert_eq!(report(&event)?["result"]["accepted"], true);
    assert_eq!(report(&start)?["result"]["accepted"], true);
    Ok(())
}

fn main() -> io::Result<()> {
    let mut sessions = HashMap::<String, Session>::new();
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let mut shutdown_marker = None;
    while let Ok(req) = receive(&mut input) {
        let p = &req["params"];
        let session = p["sessionId"].as_str().unwrap_or_default();
        let method = req["method"].as_str().unwrap_or_default();
        let result = match method {
            "hello" => Some(p.clone()),
            "pages.open" | "pages.refresh" | "pages.dispatch" => {
                if method == "pages.dispatch"
                    && matches!(p["action"].as_str(), Some("task" | "crash" | "invalid"))
                {
                    if p["action"] == "task" {
                        check_report_replay(&mut input, &mut out)?;
                    }
                    let task_id = p["action"].as_str().expect("task action");
                    for (name, params) in [
                        ("task.start", json!({"callId":p["callId"],"taskId":task_id})),
                        (
                            "task.complete",
                            json!({"taskId":task_id,"outcome":"succeeded"}),
                        ),
                    ] {
                        send(&mut out, &json!({"id":name,"method":name,"params":params}))?;
                        let reply = receive(&mut input)?;
                        assert_eq!(reply["id"], name);
                        assert!(reply.get("result").is_some());
                        if name == "task.complete" {
                            send(
                                &mut out,
                                &json!({"id":"retry","method":name,"params":params}),
                            )?;
                            assert_eq!(receive(&mut input)?["result"], reply["result"]);
                            for (method, changed) in [
                                (name, json!({"taskId":task_id,"outcome":"failed"})),
                                ("task.progress", json!({"taskId":task_id,"value":0.5})),
                            ] {
                                send(
                                    &mut out,
                                    &json!({"id":"late","method":method,"params":changed}),
                                )?;
                                assert!(receive(&mut input)?.get("error").is_some());
                            }
                        }
                        if p["action"] == "crash" {
                            std::process::exit(8);
                        }
                    }
                }
                if method == "pages.dispatch" && p["action"] == "wait" {
                    shutdown_marker = p["values"]["path"].as_str().map(std::path::PathBuf::from);
                    send(
                        &mut out,
                        &json!({"id":"mode","method":"lifecycle.setMode","params":{"mode":"follow_gui"}}),
                    )?;
                    assert_eq!(receive(&mut input)?["result"]["mode"], "follow_gui");
                }
                let mut view = sessions.entry(session.to_owned()).or_default().render(p);
                if p["action"] == "invalid" {
                    view["nodes"][1]["id"] = json!("summary");
                }
                Some(view)
            }
            "pages.close" => {
                sessions.remove(session);
                Some(json!({}))
            }
            "entry.invoke" if p["handler"] == "read" => lines(
                p["arguments"]["path"].as_str().unwrap_or_default(),
                p["arguments"]["offset"].as_u64().unwrap_or_default() as usize,
            ),
            "shutdown" | "cancel" => Some(json!({})),
            _ => None,
        };
        let response = match result {
            Some(v) => json!({"id":req["id"],"result":v}),
            None => {
                json!({"id":req["id"],"error":{"code":"invalid_input","message":"Invalid text or request"}})
            }
        };
        send(&mut out, &response)?;
        if method == "shutdown" {
            if let Some(marker) = shutdown_marker {
                std::fs::File::create_new(&marker)?;
                while marker.exists() {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
            break;
        }
    }
    Ok(())
}

#[test]
fn rejects_relative_paths_before_reading() {
    let page =
        Session::default().render(&json!({"action":"read","values":{"path":"relative.txt"}}));
    assert_eq!(page["nodes"][1]["id"], "read_error");
}
