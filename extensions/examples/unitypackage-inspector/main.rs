//! Read-only inspector for Unity's gzip-compressed tar package format.
//! Members are streamed, never extracted. Display paths are treated as text.
use flate2::read::MultiGzDecoder;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    fs::File,
    io::{self, Read, Write},
    path::Path,
};

const PAGE: usize = 25;
const LIMIT: u64 = 2 * 1024 * 1024 * 1024;
const MAX_MEMBERS: usize = 200_000;
const MAX_FRAME: usize = 1024 * 1024;
#[derive(Default)]
struct Asset {
    path: Option<String>,
    size: Option<u64>,
}
fn octal(bytes: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(bytes).ok()?.trim_matches(['\0', ' ']);
    u64::from_str_radix(text, 8).ok()
}
fn catalogue(input: impl Read) -> Option<Vec<Value>> {
    let mut stream = MultiGzDecoder::new(input).take(LIMIT + 1);
    let mut assets = BTreeMap::<String, Asset>::new();
    let mut count = 0;
    loop {
        let mut header = [0; 512];
        stream.read_exact(&mut header).ok()?;
        if header == [0; 512] {
            stream.read_exact(&mut header).ok()?;
            if header != [0; 512] {
                return None;
            }
            // Read through final gzip footer to verify the checksum.
            let mut padding = [0; 8192];
            loop {
                let n = stream.read(&mut padding).ok()?;
                if n == 0 {
                    break;
                }
                if padding[..n].iter().any(|&b| b != 0) {
                    return None;
                }
            }
            if stream.limit() == 0 || assets.is_empty() {
                return None;
            }
            break;
        }
        count += 1;
        if count > MAX_MEMBERS {
            return None;
        }
        let checksum = octal(&header[148..156])?;
        header[148..156].fill(b' ');
        if header.iter().copied().map(u64::from).sum::<u64>() != checksum {
            return None;
        }
        let name = std::str::from_utf8(header[..100].split(|b| *b == 0).next()?).ok()?;
        let name = name.strip_prefix("./").unwrap_or(name);
        let size = octal(&header[124..136])?;
        if size > LIMIT {
            return None;
        }
        if header[156] == b'5' && size == 0 {
            continue;
        }
        if !matches!(header[156], 0 | b'0') {
            return None;
        }
        let (guid, field) = name.split_once('/')?;
        if guid.len() != 32 || !guid.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let item = assets.entry(guid.to_ascii_lowercase()).or_default();
        let mut consumed = 0;
        match field {
            "pathname" => {
                if size == 0 || size > 1024 || item.path.is_some() {
                    return None;
                }
                let mut content = vec![0; size as usize];
                stream.read_exact(&mut content).ok()?;
                let path = std::str::from_utf8(&content)
                    .ok()?
                    .trim_end_matches(['\n', '\r', '\0']);
                if path.is_empty() || path.chars().any(char::is_control) {
                    return None;
                }
                item.path = Some(path.to_owned());
                consumed = size;
            }
            "asset" if item.size.replace(size).is_some() => return None,
            _ => {}
        }
        let skip = size.div_ceil(512) * 512 - consumed;
        if io::copy(&mut stream.by_ref().take(skip), &mut io::sink()).ok()? != skip {
            return None;
        }
    }
    let mut rows = assets
        .into_iter()
        .map(|(guid, item)| {
            Some(json!({"path":item.path?,"guid":guid,"bytes":item.size.unwrap_or_default()}))
        })
        .collect::<Option<Vec<_>>>()?;
    rows.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    Some(rows)
}
fn inspect(path: &str, offset: usize) -> Option<Value> {
    let path = Path::new(path);
    if !path.is_absolute() || !path.extension()?.eq_ignore_ascii_case("unitypackage") {
        return None;
    }
    let metadata = path.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > LIMIT {
        return None;
    }
    let rows = catalogue(io::BufReader::new(File::open(path).ok()?))?;
    if offset >= rows.len() {
        return None;
    }
    let end = (offset + PAGE).min(rows.len());
    Some(
        json!({"assets":&rows[offset..end],"total":rows.len(),"offset":offset,"hasMore":end<rows.len()}),
    )
}
#[derive(Default)]
struct Session {
    path: String,
    offset: usize,
}
impl Session {
    fn render(&mut self, p: &Value) -> Value {
        let (title, choose, open, path, guid, bytes, error, description) = match p["locale"]
            .as_str()
            .unwrap_or("en")
            .split('-')
            .next()
        {
            Some("zh") => (
                "资源清单",
                "Unity 资源包",
                "解析",
                "资源路径",
                "标识符",
                "字节",
                "无法读取资源包，请检查文件和格式。",
                "只读取资源包中的路径、标识符和大小，不会解压到项目。",
            ),
            Some("ja") => (
                "アセット一覧",
                "Unity パッケージ",
                "解析",
                "パス",
                "識別子",
                "バイト",
                "ファイルまたは形式を確認してください。",
                "パス、識別子、サイズのみ読み取ります。プロジェクトへの展開は行いません。",
            ),
            _ => (
                "Assets",
                "Unity package",
                "Inspect",
                "Asset path",
                "GUID",
                "Bytes",
                "Cannot read this package. Check its path and format.",
                "Shows paths, identifiers and sizes without extracting files into your project.",
            ),
        };
        if p["pageId"] == "about" {
            return json!({"nodes":[{"id":"summary","type":"text","text":description}]});
        }
        match p["action"].as_str() {
            Some("inspect") => {
                self.path = p["values"]["path"].as_str().unwrap_or_default().to_owned();
                self.offset = 0;
            }
            Some("previous") => self.offset = self.offset.saturating_sub(PAGE),
            Some("next") => self.offset = self.offset.saturating_add(PAGE),
            _ => {}
        }
        let mut nodes = vec![
            json!({"type":"form","id":"source","children":[{"type":"file","id":"path","label":choose,"value":self.path,"extensions":["unitypackage"]},{"type":"button","id":"inspect","label":open,"action":"inspect"}]}),
        ];
        if !self.path.is_empty() {
            if let Some(result) = inspect(&self.path, self.offset) {
                let rows: Vec<_> = result["assets"]
                    .as_array()
                    .expect("array")
                    .iter()
                    .map(|v| json!([v["path"], v["guid"], v["bytes"].to_string()]))
                    .collect();
                nodes.push(json!({"type":"detail","id":"count","label":title,"value":format!("{}–{} / {}",self.offset+1,self.offset+rows.len(),result["total"])}));
                let mut table =
                    json!({"type":"table","id":"assets","columns":[path,guid,bytes],"rows":rows});
                if self.offset > 0 {
                    table["previousAction"] = json!("previous")
                }
                if result["hasMore"] == true {
                    table["nextAction"] = json!("next")
                }
                nodes.push(table);
            } else {
                nodes.push(json!({"type":"error","id":"parse_error","text":error}));
            }
        }
        json!({"nodes":nodes})
    }
}
fn main() -> io::Result<()> {
    let mut sessions = HashMap::<String, Session>::new();
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let mut size = [0; 4];
    while input.read_exact(&mut size).is_ok() {
        let n = u32::from_le_bytes(size) as usize;
        if !(1..=MAX_FRAME).contains(&n) {
            break;
        }
        let mut data = vec![0; n];
        input.read_exact(&mut data)?;
        let req: Value = serde_json::from_slice(&data)?;
        let p = &req["params"];
        let session = p["sessionId"].as_str().unwrap_or_default();
        let method = req["method"].as_str().unwrap_or_default();
        let result = match method {
            "hello" => Some(p.clone()),
            "pages.open" | "pages.refresh" | "pages.dispatch" => {
                Some(sessions.entry(session.to_owned()).or_default().render(p))
            }
            "pages.close" => {
                sessions.remove(session);
                Some(json!({}))
            }
            "entry.invoke" if p["handler"] == "inspect" => inspect(
                p["arguments"]["path"].as_str().unwrap_or_default(),
                p["arguments"]["offset"].as_u64().unwrap_or_default() as usize,
            ),
            "shutdown" | "cancel" => Some(json!({})),
            _ => None,
        };
        let response = match result {
            Some(v) => json!({"id":req["id"],"result":v}),
            None => {
                json!({"id":req["id"],"error":{"code":"invalid_input","message":"Invalid package or request"}})
            }
        };
        let bytes = serde_json::to_vec(&response)?;
        out.write_all(&(bytes.len() as u32).to_le_bytes())?;
        out.write_all(&bytes)?;
        out.flush()?;
        if method == "shutdown" {
            break;
        }
    }
    Ok(())
}
