use super::*;
use crate::render::Renderer;

fn file(head: &str, body: &str) -> String {
    format!("//! rustcut effect 1\n//! id: test\n//! name: Test\n{head}\n{body}")
}
fn check(text: &str) -> Result<Module, Wrong> {
    Ok(guarded(read_effect(text)?.look())?.0)
}
/// how many loops there are, and that each begins with its way out
fn guards(module: &Module) -> usize {
    fn count(b: &Block, name: &dyn Fn(Handle<Function>) -> bool) -> usize {
        let inside = |s: &Statement| match s {
            Statement::Block(b) => count(b, name),
            Statement::If { accept, reject, .. } => count(accept, name) + count(reject, name),
            Statement::Switch { cases, .. } => cases.iter().map(|c| count(&c.body, name)).sum(),
            Statement::Loop { body, continuing, .. } => {
                let [Statement::Call { function, .. }, Statement::If { accept, .. }, ..] = &body[..] else { panic!("{body:?}") };
                assert!(name(*function) && matches!(accept[..], [Statement::Break]));
                1 + count(body, name) + count(continuing, name)
            }
            _ => 0,
        };
        b.iter().map(inside).sum()
    }
    let name = |h: Handle<Function>| module.functions[h].name.as_deref() == Some("rustcut_spent");
    module.functions.iter().map(|(_, f)| count(&f.body, &name)).sum()
}
const PLAIN: &str = "fn draw(uv: vec2f) -> vec4f { return src_at(uv); }";

/// Whoever writes one like ours has to be able to.
#[test]
fn all_of_ours_would_be_let_in() {
    let gpu = Gpu::headless().unwrap();
    let (mut most, chain) = (Cost::default(), Renderer::new(gpu.clone()).chain);
    for k in EffectKind::all().chain(TransKind::all().map(|t| &t.look)).filter(|k| k.key != LUT) {
        let key = format!("{}{}", if k.key.starts_with("to_") { "to_file:" } else { "file:" }, k.key).leak();
        let kind =
            EffectKind { key, name: "", group: "", search: "", values: k.values, passes: k.passes, room: Room::No, shader: k.shader };
        let (_, c) = guarded(&kind).unwrap_or_else(|e| panic!("{}: {e}", k.key));
        println!("{} {} {}", k.key, c.once, c.long);
        most = Cost { once: most.once.max(c.once), long: most.long.max(c.long), loops: false };
        // some are never given all of their values at the most
        if let Err(e) = chain.load(&gpu, &kind) {
            panic!("{}: {e}", k.key);
        }
    }
    assert!(most.once < WORK / 4 && most.long < LONGEST / 3, "{} {}", most.once, most.long);
}

#[test]
fn it_works_and_its_loops_end() {
    let gpu = Gpu::headless().unwrap();
    assert_eq!(try_effect(&gpu, &file("", PLAIN)), Ok(()));
    let body = "fn draw(uv: vec2f) -> vec4f {
        var sum = vec4f(0.0);
        /* for /* while */ { */ // loop {
        for (var i = 0; i < 100; i++) { sum += src_at(uv + f32(i) * to_uv(vec2f(1.0, 0.0))); }
        var n = 0u;
        while n < 50u { n++; if n == 7u { continue; } sum.a += 0.0; }
        loop { n++; if n > 90u { break; } continuing { n += 1u; } }
        return sum / 100.0;
    }";
    assert_eq!(try_effect(&gpu, &file("", body)), Ok(()));
    // without an end in all ways there are, in a function too, and with a value at its end only
    let endless = [
        "loop { x += 1.0; }",
        "while x > -1.0 { x += 1.0; }",
        "for (;;) { x += 1.0; }",
        "for (var i = 0; i < 1000; i++) { for (var k = 0; k < 1000; k++) { x += src_at(vec2f(x)).r; } }",
        "loop { if x < 0.0 { break; } continue; }",
        "loop { switch u32(x) { case 0u: { continue; } default: { } } }",
        "loop { x += 1.0; loop { x += 1.0; } }",
        "for (var i = 0.0; i < v.many; i += 1.0) { x += 1.0; }",
    ];
    for l in endless {
        let body =
            format!("fn slow() -> f32 {{ var x = 1.0; {l} return x; }}\nfn draw(uv: vec2f) -> vec4f {{ return src_at(uv) * slow(); }}");
        let r = try_effect(&gpu, &file("//! value: many number max 100000", &body));
        assert!(r.as_ref().is_err_and(|e| e.says.contains("too long")), "{l}: {r:?}");
    }
}

/// What naga takes for the end of a line is not what everybody takes for one.
#[test]
fn no_loop_hides_in_a_comment() {
    for end in ['\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'] {
        let hidden = format!(
            "fn draw(uv: vec2f) -> vec4f {{
                var i = 0u;
                let n = select(1u, 4000000000u, uv.x > 0.2 && uv.x < 0.4);
                // {end} loop {{ /*
                loop ( */ if i < n {{ i++; continue; }}
                // {end} /*
                ) */ {{ break; }}
                }}
                return src_at(uv);
            }}"
        );
        let module = check(&file("", &hidden)).unwrap_or_else(|e| panic!("{end:?}: {e}"));
        assert_eq!(guards(&module), 1, "{end:?}");
    }
    // a loop in what comes after each round of another
    let nested =
        "fn draw(uv: vec2f) -> vec4f { var i = 0u; loop { continuing { while i < 9u { i++; } break if i > 5u; } } return src_at(uv); }";
    assert_eq!(guards(&check(&file("", nested)).unwrap()), 2);
}

/// what the loops of `body` have left of `WORK` at the end, and how often `i` was counted up
fn rounds(gpu: &Gpu, body: &str) -> f32 {
    let text = file("", body);
    let kind = read_effect(&text).unwrap().look();
    let (_, cost) = guarded(kind).unwrap();
    let mut chain = Chain::new(gpu, gpu.device.create_sampler(&Default::default()));
    chain.left = for_loops(WORK, kind, cost).unwrap();
    let pipe = chain.load(gpu, kind).unwrap().passes.remove(0);
    let [input, out] = [(); 2].map(|()| canvas(&gpu.device, 8, 8, DEEP));
    let all = [0.0, 0.0, 1.0, 1.0];
    let scene = Scene { rect: all, all, unit: 8.0, solid: false, time: 0.0, frame: 0, seed: 0, clip: 0, turn: [0.0; 4] };
    let (mut enc, white) = (gpu.device.create_command_encoder(&Default::default()), chain.white.clone());
    let e = EffectNow::plain(kind);
    // `last` is off, so nothing changes the number
    chain.pass_on(gpu, &mut enc, &pipe, [&input, &input], &white, (&e, scene, false), &out, None);
    let bytes = read(gpu, enc, &out, [0, 0, 1, 1]).unwrap();
    unhalf(u16::from_le_bytes([bytes[0], bytes[1]]))
}

#[test]
fn a_condition_and_a_copy_cost_what_they_are() {
    let gpu = Gpu::headless().unwrap();
    // 64 looks in the condition of a loop that never goes around: about 9 of them are as much as a pixel may do
    let heavy = (0..64).map(|i| format!("s += src_at(p + {i}.0).r;")).collect::<String>();
    let looks = |n: u32| {
        format!(
            "fn heavy(p: vec2f) -> f32 {{ var s = 0.0; {heavy} return s; }}
            fn draw(uv: vec2f) -> vec4f {{
                var many = 0u;
                for (var i = 0u; i < {n}u; i++) {{ while heavy(uv + f32(i)) > 1e9 {{ }} many = i + 1u; }}
                return vec4f(f32(many));
            }}"
        )
    };
    assert_eq!(rounds(&gpu, &looks(5)), 5.0);
    let e = try_effect(&gpu, &file("", &looks(1000))).unwrap_err();
    assert!(e.says.contains("too long"), "{e}");

    // a round costs something also when nothing is in it
    let empty = |n: u32| format!("fn draw(uv: vec2f) -> vec4f {{ for (var i = 0u; i < {n}u; i++) {{ }} return src_at(uv); }}");
    assert_eq!(try_effect(&gpu, &file("", &empty(1500))), Ok(()));
    assert!(try_effect(&gpu, &file("", &empty(3500))).is_err());
    let hard = |f: &str| {
        let body = format!("fn draw(uv: vec2f) -> vec4f {{ var x = uv.x; {} return vec4f(x); }}", format!("x = {f};").repeat(100));
        guarded(read_effect(&file("", &body)).unwrap().look()).unwrap().1.once
    };
    assert_eq!(hard("atan2(x, uv.y)") - hard("max(x, uv.y)"), 700);

    let body = |n: u32| {
        format!(
            "fn draw(uv: vec2f) -> vec4f {{
                var a: array<vec4f, 500>; var b: array<vec4f, 500>;
                for (var i = 0u; i < {n}u; i++) {{ a[i % 500u] = uv.xyxy; b = a; }}
                return b[0] + 1.0;
            }}"
        )
    };
    assert_eq!(try_effect(&gpu, &file("", &body(20))), Ok(()));
    let e = try_effect(&gpu, &file("", &body(100))).unwrap_err();
    assert!(e.says.contains("too long"), "{e}");
}

/// Constants of constants: this is 600 bytes and would need gigabytes.
fn bomb() -> String {
    let eight = |i: usize| (0..8).map(|_| format!("a{i}")).collect::<Vec<_>>().join(",");
    let grown: String = (1..7).map(|i| format!("const a{i} = array({});\n", eight(i - 1))).collect();
    let used: String = (0..40).map(|i| format!("let x{i} = a6;")).collect();
    file("", &format!("const a0 = 1.0;\n{grown}fn draw(uv: vec2f) -> vec4f {{ {used} return src_at(uv); }}"))
}

/// Not a test: `a_text_that_fills_the_memory_ends_only_the_one_that_tries_it` starts it.
#[test]
#[ignore = "it is started by another test"]
fn reads_what_fills_the_memory() {
    if std::env::var_os("RUSTCUT_BOMB").is_some() {
        println!("read: {:?}", read_carefully(&bomb()));
    }
}

#[test]
fn a_text_that_fills_the_memory_ends_only_the_one_that_tries_it() {
    let mut c = std::process::Command::new(std::env::current_exe().unwrap());
    c.args(["--ignored", "--exact", "--nocapture", "render::effect_file::tests::reads_what_fills_the_memory"]).env("RUSTCUT_BOMB", "1");
    let out = c.output().unwrap();
    let (said, why) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.code() == Some(1) && why.contains("error: It needs too much memory"), "{said}\n{why}");
}

/// What a person who wants to harm somebody would write.
#[test]
fn what_is_hostile_is_refused() {
    let says = |text: &str, what: &str| {
        let r = check(text);
        assert!(r.as_ref().is_err_and(|e| e.to_string().contains(what)), "{what}: {:?}", r.map(|_| ()));
    };
    let body = |b: &str| file("", &format!("{b}\n{PLAIN}"));
    says(&body("@group(2) @binding(0) var<storage, read_write> out: array<u32>;"), "can only read");
    says(&body("@group(0) @binding(0) var<uniform> two: vec4f;"), "can only read");
    says(&body("var<workgroup> w: u32;"), "can only read");
    says(&body("var<private> a: array<f32, 100000>;"), "too large");
    says(&body("fn big() { var a: array<array<vec4f, 1000>, 1000>; a[1][1] = vec4f(1.0); }"), "too large");
    says(&body("override n: u32 = 5u;"), "const");
    says(&body("fn f() { rustcut_left = 9u; }"), "taken");
    says(&body("fn f(n: u32) -> u32 { return f(n + 1u); }"), "recursive");
    says(
        &body(
            "fn f() -> f32 { var a: array<vec4f, 1000>; var b: array<vec4f, 1000>; var c: array<vec4f, 1000>; return a[1].x + b[1].x + c[1].x; }",
        ),
        "together",
    );
    says(&body("var<private> a: array<vec4f, 1000>; var<private> b: array<vec4f, 1000>; var<private> c: array<vec4f, 1000>;"), "together");
    // each calls the one before twice
    let bomb = (1..40).fold("fn g0(x: f32) -> f32 { return x + 1.0; }".to_string(), |s, i| {
        s + &format!("\nfn g{i}(x: f32) -> f32 {{ return g{0}(x) + g{0}(x + 1.0); }}", i - 1)
    });
    says(&file("", &format!("{bomb}\nfn draw(uv: vec2f) -> vec4f {{ return vec4f(g39(uv.x)); }}")), "too much work");
    says(&file("//! value: from number", PLAIN), "taken");
    says(&file("//! value: loop number", PLAIN), "taken");
    says(&(file("", PLAIN) + &" ".repeat(FILE_LETTERS)), "too large");
    says(&file("", &format!("fn draw(uv: vec2f) -> vec4f {{ return vec4f({}1.0{}); }}", "(".repeat(5000), ")".repeat(5000))), "");
    says(&body(&"{".repeat(5000)), "");
}

#[test]
fn a_mistake_is_one_sentence_with_its_line() {
    let of = |body: &str| check(&file("", body)).unwrap_err();
    let e = of("fn draw(uv: vec2f) -> vec4f {\n    for (var i = 0; i < 3; i++) { }\n    return colour_at(uv);\n}");
    assert_eq!(e, Wrong { line: Some(7), says: "no definition in scope for identifier: `colour_at`".into() });
    let e = of("fn draw(uv: vec2f) -> vec4f {\n    return uv;\n}");
    assert_eq!(e.line, Some(5), "{e}");
    assert!(!e.says.contains('\n') && e.says.len() < 200, "{e}");
    let e = of("fn other(uv: vec2f) -> vec4f { return src_at(uv); }");
    assert!(e.says.contains("draw") && e.line.is_none(), "{e}");
    let e = of("fn draw(uv: vec2f) -> vec4f {\n    return src_at(uv)\n}");
    // where it was noticed
    assert_eq!(e.line, Some(7), "{e}");
}

/// Alone an effect may do a lot, 64 of them together may not do 64 times that.
#[test]
fn all_effects_of_a_picture_share_what_it_may_cost() {
    let gpu = Gpu::headless().unwrap();
    // it says how much its loops had
    let body = "fn draw(uv: vec2f) -> vec4f { for (var i = 0; i < 1; i++) { } return vec4f(f32(e.left)); }";
    let text = file("", body).replace("id: test", "id: shares");
    effect_file_tried(&text, Some(std::path::Path::new("/x/shares.wgsl")), Ok(()));
    let kind = EffectKind::find("file:shares").unwrap();
    let mut chain = Chain::new(&gpu, gpu.device.create_sampler(&Default::default()));
    let input = canvas(&gpu.device, 8, 8, DEEP);
    let all = [0.0, 0.0, 1.0, 1.0];
    let scene = Scene { rect: all, all, unit: 8.0, solid: false, time: 0.0, frame: 0, seed: 0, clip: 0, turn: [0.0; 4] };
    let mut had = |many: usize| {
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let out = chain.run(&gpu, &mut enc, &input, &vec![EffectNow::plain(kind); many], scene, &Default::default());
        let bytes = read(&gpu, enc, &out.unwrap(), [0, 0, 1, 1]).unwrap();
        (unhalf(u16::from_le_bytes([bytes[0], bytes[1]])), chain.left)
    };
    let alone = had(64);
    assert!(alone.0 > 32000.0, "{alone:?}");
    chain.begin_picture(Some((8, 8)));
    let mut had = |many: usize| {
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        let out = chain.run(&gpu, &mut enc, &input, &vec![EffectNow::plain(kind); many], scene, &Default::default()).unwrap();
        // what they draw has gone to the card without this, one by one
        drop(enc);
        let bytes = read(&gpu, gpu.device.create_command_encoder(&Default::default()), &out, [0, 0, 1, 1]).unwrap();
        let (drawn, left) = (unhalf(u16::from_le_bytes([bytes[0], bytes[1]])), chain.left as f32);
        // some drivers round to a half float and some cut it off
        // and with next to nothing left the loop ends at once, then the picture stays as it was
        assert!((drawn - left).abs() <= left / 1024.0 || left < 100.0, "{drawn} {left}");
        (chain.left, chain.room)
    };
    assert_eq!(had(8).0, alone.1, "the first eight have all they may have");
    let (left, room) = had(56);
    assert!(left < alone.1 / 20 && room >= 0.0, "{left} {room}");
    let told = |out: bool| chain.crowded.iter().filter(|c| c.out == out).count();
    assert!(told(false) > 20 && told(true) > 0 && told(false) + told(true) == 55, "{} {}", told(false), told(true));

    // without loops one costs next to nothing, and nobody goes without
    let text = file("", "fn draw(uv: vec2f) -> vec4f { return src_at(uv) + 1.0; }").replace("id: test", "id: light");
    effect_file_tried(&text, Some(std::path::Path::new("/x/light.wgsl")), Ok(()));
    let many = vec![EffectNow::plain(EffectKind::find("file:light").unwrap()); 64];
    chain.begin_picture(Some((8, 8)));
    // the picture of the clip is larger than the canvas
    let large = canvas(&gpu.device, 16, 16, DEEP);
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    super::super::begin(&mut enc, &large.create_view(&Default::default()), wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT));
    let out = chain.run(&gpu, &mut enc, &large, &many, scene, &Default::default()).unwrap();
    let bytes = read(&gpu, enc, &out, [0, 0, 1, 1]).unwrap();
    assert_eq!((unhalf(u16::from_le_bytes([bytes[0], bytes[1]])), chain.crowded.len()), (64.0, 0));
}
