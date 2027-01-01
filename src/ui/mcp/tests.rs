use super::*;
use crate::mcp::MODERN;
use crate::mcp::door::{file, relay};
use crate::model::{Clip, Fps, Kind, TextStyle};
use crate::render::{Gpu, Renderer};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Write, pipe};
use std::sync::mpsc::{Receiver, channel};

/// A program that is connected, in a thread of its own, because the window answers in this one.
struct Program {
    to: PipeWriter,
    answers: Receiver<Value>,
    count: u64,
}
impl Program {
    fn new() -> Program {
        let ((a, to), (from, b)): ((PipeReader, PipeWriter), (PipeReader, PipeWriter)) = (pipe().unwrap(), pipe().unwrap());
        let d = config_dir();
        std::thread::spawn(move || relay(&d, a, b, &list()).unwrap());
        let (tx, answers) = channel();
        std::thread::spawn(move || {
            for l in BufReader::new(from).lines().map_while(Result::ok) {
                let _ = tx.send(serde_json::from_str(&l).unwrap());
            }
        });
        Program { to, answers, count: 0 }
    }
    fn say(&mut self, tool: &str, args: Value) {
        self.count += 1;
        let meta = json!({
            "io.modelcontextprotocol/protocolVersion": MODERN,
            "io.modelcontextprotocol/clientInfo": { "name": "tester", "version": "1" },
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        let params = json!({ "name": tool, "arguments": args, "_meta": meta });
        writeln!(self.to, "{}", json!({ "jsonrpc": "2.0", "id": self.count, "method": "tools/call", "params": params })).unwrap();
    }
    /// its answer, while the window goes on and `each` looks at it
    fn hear(&mut self, ed: &mut Editor, mut each: impl FnMut(&mut Editor)) -> Result<String, String> {
        let begin = Instant::now();
        loop {
            ed.mcp_tick();
            each(ed);
            if let Ok(v) = self.answers.recv_timeout(Duration::from_millis(5)) {
                let words = v["result"]["content"][0]["text"].as_str().unwrap().to_string();
                return if v["result"]["isError"] == true { Err(words) } else { Ok(words) };
            }
            assert!(begin.elapsed() < Duration::from_secs(60), "no answer");
        }
    }
    fn call(&mut self, ed: &mut Editor, tool: &str, args: Value) -> Result<String, String> {
        self.say(tool, args);
        self.hear(ed, |_| ())
    }
    /// Why it gets no answer. A question that is on its way when the connection ends only hears that it ended.
    fn refused(&mut self, ed: &mut Editor) -> String {
        loop {
            let why = self.call(ed, "project", json!({})).unwrap_err();
            if !why.contains("ended before") {
                return why;
            }
        }
    }
}
fn answer(ed: &Editor, said: Said) {
    let w = ed.mcp.window.clone().unwrap();
    w.known.lock().unwrap().values_mut().filter(|k| k.1 == Some(Said::Asked)).for_each(|k| k.1 = Some(said));
}
fn film() -> Project {
    let mut p = Project { fps: Fps { num: 30, den: 1 }, ..Default::default() };
    for n in 0..3 {
        let id = p.id();
        p.tracks[0].clips.push(Clip::new(id, Kind::Text(TextStyle { text: format!("{n}"), ..Default::default() }), n * 60, 60));
    }
    p
}
/// All windows of the tests have one folder for their settings, and the last one that opens a door is the one that is found.
fn alone() -> impl Drop {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap()
}
fn editor() -> Editor {
    let mut ed = Editor::new(Default::default(), Renderer::new(Gpu::headless().unwrap()));
    ed.replace_project(film(), None);
    ed
}

#[test]
fn an_assistant_works_in_the_open_window() {
    let (_one, mut ed) = (alone(), editor());
    let mut ai = Program::new();
    ed.mcp_tick();
    assert!(ai.call(&mut ed, "project", json!({})).unwrap_err().contains("is not open"));
    assert!(!file(&config_dir()).exists() && ed.mcp.door.is_none(), "nothing listens before somebody has switched it on");

    ed.settings.ai = true;
    ed.mcp_tick();
    let said = ai.call(&mut ed, "project", json!({})).unwrap();
    assert!(said.contains("text \"1\""), "{said}");
    let run = ed.mcp.door.as_ref().unwrap().guests().pop().unwrap();
    assert_eq!(called(&ed.mcp.window.clone().unwrap(), &run), "tester");

    // the first change asks, and nothing happens before the answer
    let ids: Vec<u64> = ed.p.tracks[0].clips.iter().map(|c| c.id).collect();
    let gone = |id: u64| json!({ "steps": [{ "do": "delete", "clips": id }, { "do": "marker", "at": 1, "name": "x" }] });
    let (mut asked, steps) = (false, ed.steps().1);
    ai.say("edit", gone(ids[0]));
    let said = ai.hear(&mut ed, |ed| {
        if ed.mcp.window.as_ref().unwrap().may(&run) == Some(Said::Asked) {
            assert_eq!(ed.p.tracks[0].clips.len(), 3);
            asked = true;
            answer(ed, Said::Yes);
        }
    });
    assert!(asked && said.unwrap().contains("gone: "));
    assert_eq!((ed.p.tracks[0].clips.len(), ed.p.markers.len(), ed.steps().1), (2, 1, steps + 1), "all of it is one step");
    ai.call(&mut ed, "edit", gone(ids[1])).unwrap();
    assert_eq!(ed.p.tracks[0].clips.len(), 1);

    // each takes back what it did, and not what somebody did by hand
    ai.call(&mut ed, "undo", json!({})).unwrap();
    assert_eq!(ed.p.tracks[0].clips.len(), 2);
    ed.edit().tracks[0].clips[0].name = "mine".into();
    ed.commit();
    assert!(ai.call(&mut ed, "undo", json!({})).unwrap_err().contains("changed something since"));
    ed.undo();
    ai.call(&mut ed, "undo", json!({})).unwrap();
    assert_eq!(*ed.p, *ed.step(steps).unwrap());

    // it is told when somebody was quicker
    let state = |s: String| s.split([' ', ',']).nth(1).unwrap().parse::<u64>().unwrap();
    let seen = state(ai.call(&mut ed, "project", json!({})).unwrap());
    assert_eq!(seen, state(ai.call(&mut ed, "project", json!({})).unwrap()));
    ed.edit().tracks[0].clips[0].name = "mine".into();
    ed.commit();
    let e = ai.call(&mut ed, "edit", json!({ "steps": [{ "do": "delete", "clips": "V1" }], "state": seen })).unwrap_err();
    assert!(e.contains("changed the project since") && ed.p.tracks[0].clips.len() == 3, "{e}");

    // shown out, and switched off
    ed.mcp.door.as_ref().unwrap().end(&run);
    assert!(ai.refused(&mut ed).contains("ended your access"));
    let mut other = Program::new();
    other.call(&mut ed, "project", json!({})).unwrap();
    ai = other;
    ed.settings.ai = false;
    ed.mcp_tick();
    let begin = Instant::now();
    while file(&config_dir()).exists() {
        assert!(begin.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(ai.refused(&mut ed).contains("is not open"));
}

#[test]
fn who_may_only_read_changes_nothing() {
    let (_one, mut ed) = (alone(), editor());
    ed.settings.ai = true;
    let mut ai = Program::new();
    ed.mcp_tick();
    let before = ed.p.clone();
    for (tool, args) in [
        ("edit", json!({ "steps": [{ "do": "delete", "clips": "V1" }] })),
        ("timeline", json!({ "do": "new" })),
        ("export", json!({})),
        ("undo", json!({})),
        ("captions", json!({})),
        ("cut_words", json!({ "fillers": true })),
        ("analyse", json!({ "what": "scenes" })),
    ] {
        ai.say(tool, args);
        let e = ai.hear(&mut ed, |ed| answer(ed, Said::No)).unwrap_err();
        assert!(e.contains("does not want you to edit"), "{tool}: {e}");
    }
    ai.call(&mut ed, "project", json!({})).unwrap();
    assert!(Arc::ptr_eq(&ed.p, &before) && ed.mcp.kit.as_ref().unwrap().jobs.running().is_empty());
    ed.close_door();
}

#[test]
fn it_waits_while_somebody_drags() {
    let (_one, mut ed) = (alone(), editor());
    ed.settings.ai = true;
    let mut ai = Program::new();
    ed.mcp_tick();
    let press = |down: bool| egui::RawInput {
        events: vec![
            egui::Event::PointerMoved(egui::pos2(5.0, 5.0)),
            egui::Event::PointerButton {
                pos: egui::pos2(5.0, 5.0),
                button: egui::PointerButton::Primary,
                pressed: down,
                modifiers: Default::default(),
            },
        ],
        ..Default::default()
    };
    let ctx = ed.ctx.clone();
    ctx.run_ui(press(true), |_| ()).textures_delta.clear();
    ai.say("edit", json!({ "steps": [{ "do": "marker", "at": 1, "name": "x" }] }));
    for _ in 0..100 {
        ed.mcp_tick();
        if ed.mcp.window.is_some() {
            answer(&ed, Said::Yes);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(ed.p.markers.is_empty() && !ed.mcp.window.as_ref().unwrap().tasks.lock().unwrap().is_empty());
    ctx.run_ui(press(false), |_| ()).textures_delta.clear();
    ai.hear(&mut ed, |_| ()).unwrap();
    assert_eq!(ed.p.markers.len(), 1);
    ed.close_door();
}

#[test]
fn what_is_pasted_works_in_every_folder() {
    let [command, json] = to_paste("/opt/rust cut/it's/rustcut");
    if !cfg!(windows) {
        assert_eq!(command, r"claude mcp add rustcut -- '/opt/rust cut/it'\''s/rustcut' mcp");
    }
    let v: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["mcpServers"]["rustcut"], json!({ "command": "/opt/rust cut/it's/rustcut", "args": ["mcp"] }));
    assert_eq!(quoted("/opt/rustcut-0.5/rustcut"), "/opt/rustcut-0.5/rustcut");
}
