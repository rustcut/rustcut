use super::*;
use crate::render::Renderer;

fn file(head: &str, body: &str) -> String {
    format!("//! rustcut effect 1\n//! id: test\n//! name: Test\n{head}\n{body}")
}
fn check(text: &str) -> Result<String, Wrong> {
    guarded(read_effect(text)?.look())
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
        let (_, c) = measured(&kind).unwrap_or_else(|e| panic!("{}: {e}", k.key));
        println!("{} {} {}", k.key, c.once, c.long);
        most = Cost { once: most.once.max(c.once), long: most.long.max(c.long) };
        // some are never given all of their values at the most
        if let Err(e) = chain.load(&gpu, &kind) {
            panic!("{}: {e}", k.key);
        }
    }
    assert!(most.once < WORK / 4 && most.long < LONGEST / 4, "{} {}", most.once, most.long);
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

/// What a person who wants to harm somebody would write.
#[test]
fn what_is_hostile_is_refused() {
    let says = |text: &str, what: &str| {
        let r = check(text);
        assert!(r.as_ref().is_err_and(|e| e.to_string().contains(what)), "{what}: {:?}", r.map(|t| t.len()));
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
