use super::door::{Door, relay};
use super::*;
use crate::media::tests::{clear, dir};
use std::io::{PipeReader, PipeWriter, pipe};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant};

fn tools() -> Value {
    json!([{ "name": "echo", "inputSchema": { "type": "object" } }, { "name": "wait", "inputSchema": { "type": "object" } }])
}
/// "echo" gives back what it got, "wait" goes on until nobody wants it any more
fn answer(c: Call) -> Answer {
    if c.tool == "wait" {
        let begin = Instant::now();
        while !c.stop.load(Relaxed) {
            assert!(begin.elapsed() < Duration::from_secs(60), "nobody stopped it");
            std::thread::sleep(Duration::from_millis(5));
        }
        return Err("stopped".into());
    }
    if c.args["bad"] == true { Err("that did not work".into()) } else { Ok(vec![text(format!("{} {}", c.client, c.args))]) }
}
/// every answer to these lines
fn talk(lines: &str) -> Vec<Value> {
    let mut c = Client::of(|a, b| serve(a, b, &tools(), answer));
    let last = modern(u64::MAX, "tools/call", json!({ "name": "echo" }));
    c.say(&format!("{lines}{last}"));
    std::iter::from_fn(|| Some(c.hear()).filter(|v| v["id"] != u64::MAX)).collect()
}
fn modern(id: u64, method: &str, mut params: Value) -> String {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": MODERN,
        "io.modelcontextprotocol/clientInfo": { "name": "tester", "version": "1" },
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    format!("{}\n", json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
}
fn greeting(version: &str) -> String {
    let params =
        json!({ "protocolVersion": version, "capabilities": {}, "clientInfo": { "name": "old", "title": "Old one", "version": "1" } });
    format!(
        "{}\n{}\n",
        json!({ "jsonrpc": "2.0", "id": "hi", "method": "initialize", "params": params }),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
    )
}

#[test]
fn a_client_without_a_greeting() {
    let call = modern(3, "tools/call", json!({ "name": "echo", "arguments": { "a": 1 } }));
    let bad = modern(4, "tools/call", json!({ "name": "echo", "arguments": { "bad": true } }));
    let all = talk(&[modern(1, "server/discover", json!({})), modern(2, "tools/list", json!({})), call, bad].concat());
    let of = |id: u64| all.iter().find(|v| v["id"] == id).unwrap();
    assert_eq!(all.len(), 4);
    for v in &all {
        assert_eq!((&v["jsonrpc"], &v["result"]["resultType"]), (&json!("2.0"), &json!("complete")));
        assert_eq!(v["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "rustcut");
    }
    let about = &of(1)["result"];
    assert_eq!((&about["supportedVersions"][0], &about["capabilities"]), (&json!(MODERN), &json!({ "tools": {} })));
    for v in [about, &of(2)["result"]] {
        assert!(v["ttlMs"].as_i64().unwrap() >= 0 && v["cacheScope"] == "public");
    }
    assert_eq!(of(2)["result"]["tools"], tools());
    assert_eq!((&of(3)["result"]["content"][0]["text"], &of(3)["result"]["isError"]), (&json!("tester {\"a\":1}"), &json!(false)));
    assert_eq!((&of(4)["result"]["content"][0]["text"], &of(4)["result"]["isError"]), (&json!("that did not work"), &json!(true)));
}

#[test]
fn a_client_that_greets() {
    for (asked, got) in [("2025-11-25", "2025-11-25"), ("2025-06-18", "2025-06-18"), ("2024-11-05", "2025-11-25")] {
        let list = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;
        let call = r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"echo"}}"#;
        let all = talk(&format!("{}{list}\n{{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\"}}\n{call}\n", greeting(asked)));
        assert_eq!(all.len(), 4, "a notification gets no answer");
        assert_eq!((&all[0]["id"], &all[0]["result"]["protocolVersion"]), (&json!("hi"), &json!(got)));
        assert_eq!(all[0]["result"]["serverInfo"]["name"], "rustcut");
        assert_eq!((&all[1]["result"]["tools"], &all[2]["result"]), (&tools(), &json!({})));
        assert_eq!(all[3]["result"]["content"][0]["text"], "Old one {}");
        assert!(all.iter().all(|v| v["result"].get("resultType").is_none()));
    }
}

#[test]
fn broken_lines_get_an_answer_and_end_nothing() {
    let code = |line: &str| talk(&format!("{line}\n"))[0]["error"]["code"].as_i64().unwrap();
    assert_eq!(code("{"), -32700);
    assert_eq!(code("\u{0}\u{1}"), -32700);
    assert_eq!(code(&"[".repeat(100_000)), -32700);
    assert_eq!([code("[]"), code("1"), code("{}"), code("\"x\"")], [-32600; 4]);
    for id in ["null", "1.5", "{}", "true"] {
        assert_eq!(code(&format!(r#"{{"jsonrpc":"2.0","id":{id},"method":"ping"}}"#)), -32600);
    }
    assert_eq!(code(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#), -32602, "no version and no greeting");
    assert_eq!(code(r#"{"jsonrpc":"2.0","id":1,"method":"server/discover","params":[]}"#), -32602);
    assert_eq!(code(modern(1, "resources/list", json!({})).trim()), -32601);
    assert_eq!(code(modern(1, "tools/call", json!({ "name": "rm" })).trim()), -32602);
    assert_eq!(code(modern(1, "tools/call", json!({ "name": "echo", "arguments": [1] })).trim()), -32602);

    let strange = modern(1, "tools/list", json!({})).replace(MODERN, "1900-01-01");
    let e = &talk(&strange)[0]["error"];
    assert_eq!((&e["code"], &e["data"]["requested"]), (&json!(-32022), &json!("1900-01-01")));
    assert_eq!(e["data"]["supported"], json!(["2026-07-28", "2025-11-25", "2025-06-18"]));

    let long = format!("{{\"id\":1,\"x\":\"{}\"}}\n", "x".repeat(10 << 20));
    let all = talk(&format!("{long}\n\n{{\"result\":{{}}}}\n{}", modern(7, "ping", json!({}))));
    assert_eq!(
        (all.len(), &all[0]["error"]["code"], &all[1]["id"]),
        (2, &json!(-32600), &json!(7)),
        "the next line is read as if nothing was"
    );
    let mut out = vec![];
    serve(&b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}"[..], &mut out, &tools(), answer);
    assert!(out.is_empty(), "half a line is none");
}

#[test]
fn base64_as_everybody_writes_it() {
    for (b, want) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("~~~???", "fn5+Pz8/")] {
        assert_eq!(base64(b.as_bytes()), want);
    }
}

/// a program on the other end of two pipes
struct Client {
    count: u64,
    to: PipeWriter,
    from: BufReader<PipeReader>,
}
impl Client {
    fn of(run: impl FnOnce(PipeReader, PipeWriter) + Send + 'static) -> Client {
        let ((a, to), (from, b)) = (pipe().unwrap(), pipe().unwrap());
        std::thread::spawn(move || run(a, b));
        Client { count: 100, to, from: BufReader::new(from) }
    }
    fn new(dir: &Path) -> Client {
        let dir = dir.to_path_buf();
        Client::of(move |a, b| relay(&dir, a, b, &tools()).unwrap())
    }
    fn say(&mut self, line: &str) {
        self.to.write_all(line.as_bytes()).unwrap();
    }
    fn hear(&mut self) -> Value {
        match line(&mut self.from, usize::MAX).unwrap() {
            Line::Whole(l) => serde_json::from_slice(&l).unwrap(),
            other => panic!("{other:?}"),
        }
    }
    /// what the assistant reads, and whether it is an error
    fn call(&mut self, tool: &str, args: Value) -> (String, bool) {
        self.count += 1;
        self.say(&modern(self.count, "tools/call", json!({ "name": tool, "arguments": args })));
        let v = self.hear();
        (v["result"]["content"][0]["text"].as_str().unwrap().into(), v["result"]["isError"] == true)
    }
}
fn stop(id: u64) -> String {
    format!("{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/cancelled\",\"params\":{{\"requestId\":{id}}}}}\n")
}

#[test]
fn a_cancelled_call_is_silent_and_too_many_are_refused() {
    let mut c = Client::of(|a, b| serve(a, b, &tools(), answer));
    c.say(&modern(1, "tools/call", json!({ "name": "wait" })));
    c.say(&modern(1, "tools/call", json!({ "name": "echo" })));
    assert_eq!(c.hear()["error"]["code"], -32600, "its number is taken");
    c.say(&stop(1));
    c.say(&modern(2, "tools/call", json!({ "name": "echo" })));
    assert_eq!(c.hear()["id"], 2);

    for id in 11..=(WAITING as u64 + 13) {
        c.say(&modern(id, "tools/call", json!({ "name": "wait" })));
    }
    let v = c.hear();
    assert_eq!((&v["error"]["code"], v["id"].as_u64().unwrap() > WAITING as u64 + 10), (&json!(-32603), true));
}

fn door(d: &Path) -> Door {
    Door::open(d, tools(), Arc::new(answer)).unwrap()
}
fn port(d: &Path) -> u16 {
    let v: Value = serde_json::from_slice(&std::fs::read(door::file(d)).unwrap()).unwrap();
    v["port"].as_u64().unwrap() as u16
}

#[test]
fn an_open_window_is_found_and_found_again() {
    let d = dir("mcp-door");
    let mut c = Client::new(&d);
    c.say(&modern(5, "tools/list", json!({})));
    assert_eq!(c.hear()["result"]["tools"], tools(), "also without a window");
    let (said, bad) = c.call("echo", json!({}));
    assert!(bad && said.contains("is not open"));

    for n in 0..2 {
        let door = door(&d);
        assert_eq!(c.call("echo", json!({ "n": n })), (format!("tester {{\"n\":{n}}}"), false));
        assert_eq!(c.call("echo", json!({ "bad": true })), ("that did not work".into(), true));
        assert_eq!(door.guests().len(), 1);
        c.say(&modern(n, "tools/call", json!({ "name": "wait" })));
        std::thread::sleep(Duration::from_millis(50));
        c.say(&stop(n));
        assert!(!c.call("echo", json!({})).1, "the window goes on after a call was cancelled");
        drop(door);
        // the first call can still be on its way when the connection ends
        let said = (0..100).map(|_| c.call("echo", json!({}))).inspect(|a| assert!(a.1)).find(|a| !a.0.contains("ended before"));
        assert!(said.unwrap().0.contains("is not open"));
    }
    clear(&d);
}

#[test]
fn nothing_listens_when_it_is_off() {
    let d = dir("mcp-off");
    let door = door(&d);
    let port = port(&d);
    assert!(TcpStream::connect(("127.0.0.1", port)).is_ok());
    drop(door);
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    assert!(!door::file(&d).exists());
    clear(&d);
}

#[test]
fn only_this_user_can_read_the_secret() {
    let d = dir("mcp-secret");
    // one that was there with other rights does not give them on
    std::fs::write(door::file(&d), "old").unwrap();
    let door = door(&d);
    #[cfg(unix)]
    {
        let rights = std::fs::metadata(door::file(&d)).unwrap().permissions();
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&rights) & 0o777, 0o600);
    }
    let (first, secret) = (port(&d), std::fs::read(door::file(&d)).unwrap());
    // the window that was used last is the one that is found, and only that one takes its file away
    let second = self::door(&d);
    assert!(port(&d) != first && std::fs::read(door::file(&d)).unwrap() != secret);
    door.announce().unwrap();
    assert_eq!(port(&d), first);
    drop(second);
    assert_eq!(port(&d), first);
    clear(&d);
}

#[test]
fn strangers_do_not_get_in() {
    let d = dir("mcp-stranger");
    let door = door(&d);
    let port = port(&d);
    let try_it = |words: &[u8]| {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let _ = s.write_all(words);
        let _ = s.shutdown(Shutdown::Write);
        let mut out = vec![];
        let _ = s.read_to_end(&mut out);
        String::from_utf8(out).unwrap()
    };
    // a web page, a guess, a line without an end, a call without a greeting
    assert_eq!(try_it(b"POST / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n{\"chance\":\"1\",\"run\":\"1\"}"), "");
    assert_eq!(try_it(&[b'x'; 100_000]), "");
    assert_eq!(try_it(modern(1, "tools/list", json!({})).as_bytes()), "");
    let guess = format!("{{\"chance\":\"1\",\"run\":\"1\"}}\n{{\"proof\":\"{}\"}}\n{}", "0".repeat(64), modern(1, "tools/list", json!({})));
    let said = try_it(guess.as_bytes());
    assert_eq!(said.lines().count(), 1, "only the number it has to answer to");
    // what the door said proves nothing when it is said back
    let echo: Value = serde_json::from_str(said.trim()).unwrap();
    assert!(
        !try_it(
            format!("{{\"chance\":\"1\",\"run\":\"1\"}}\n{{\"proof\":{}}}\n{}", echo["proof"], modern(1, "tools/list", json!({})))
                .as_bytes()
        )
        .contains("tools")
    );
    assert!(door.guests().is_empty());

    // with another secret the program notices it too
    let file = door::file(&d);
    let right = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, json!({ "port": port, "secret": "0".repeat(64) }).to_string()).unwrap();
    assert!(Client::new(&d).call("echo", json!({})).0.contains("is not open"));
    std::fs::write(&file, right).unwrap();
    assert!(!Client::new(&d).call("echo", json!({})).1);
    drop(door);
    clear(&d);
}

#[test]
fn only_so_many_at_once() {
    let d = dir("mcp-many");
    let door = door(&d);
    let to = ("127.0.0.1", port(&d));
    // somebody who only opens connections and says nothing
    let mut all: Vec<TcpStream> = (0..30).map(|_| TcpStream::connect(to).unwrap()).collect();
    let waits = |s: &mut TcpStream| {
        s.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
        s.read(&mut [0]).is_err_and(|e| matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut))
    };
    assert_eq!(all.iter_mut().map(waits).filter(|w| *w).count(), 8);
    // they are shown out after a while, and then there is room
    let begin = Instant::now();
    while Client::new(&d).call("echo", json!({})).1 {
        assert!(begin.elapsed() < Duration::from_secs(60));
    }
    drop(door);
    clear(&d);
}

#[test]
fn who_was_shown_out_stays_out() {
    let d = dir("mcp-out");
    let door = door(&d);
    let (mut c, mut other) = (Client::new(&d), Client::new(&d));
    c.call("echo", json!({}));
    let run = door.guests().pop().unwrap();
    other.call("echo", json!({}));
    door.end(&run);
    for _ in 0..2 {
        assert!(c.call("echo", json!({})).0.contains("ended your access"));
    }
    // also in the middle of a call
    let mut c = Client::new(&d);
    c.call("echo", json!({}));
    c.say(&modern(9, "tools/call", json!({ "name": "wait" })));
    door.end(&door.guests().pop().unwrap());
    let v = c.hear();
    assert!(v["result"]["content"][0]["text"].as_str().unwrap().contains("ended your access"), "{v}");
    assert!(!other.call("echo", json!({})).1, "the others stay");
    drop(door);
    clear(&d);
}

#[test]
fn a_client_that_vanishes_leaves_nothing_behind() {
    let d = dir("mcp-gone");
    let door = door(&d);
    for _ in 0..20 {
        let mut c = Client::new(&d);
        c.call("echo", json!({}));
        // and this one is still worked on
        c.say(&modern(2, "tools/call", json!({ "name": "wait" })));
    }
    let begin = Instant::now();
    while !door.guests().is_empty() {
        assert!(begin.elapsed() < Duration::from_secs(30), "{} are still here", door.guests().len());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(!Client::new(&d).call("echo", json!({})).1, "there is room again");
    drop(door);
    clear(&d);
}
