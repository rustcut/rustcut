# Your own effects and transitions

An effect is one text file that ends with `.wgsl`. It has sliders, keyframes, masks and everything else that the effects of rustcut have.

In the library, tab Effects or Transitions, the **+** beside the search has **New effect**. It writes one that works and opens its folder. Open the file with any text editor. Whenever you save it, rustcut shows it as it is now, on its card and on your clips. When there is a mistake in it, the line is said above the cards, and your clips keep the version before.

Files of others go into the same folder: drop them on the library, or take **Add files** behind the +.

## A complete one

```wgsl
//! rustcut effect 1
//! id: anna-old-screen
//! name: Old screen
//! words: scanlines tv retro monitor
//! by: Anna
//! value: lines   number   min 20  max 500  step 1  default 180  name "Lines"
//! value: dark    percent  default 45  name "Strength"
//! value: spread  length   max 3  default 0.4  name "Colour fringe"
//! value: tint    colour   default #b8ffd0  name "Colour"
//! value: moves   switch   default on  name "Moves"

fn draw(uv: vec2f) -> vec4f {
    let aside = to_uv(vec2f(px(v.spread), 0.0));
    let c = src_at(uv);
    let rgb = vec3f(src_at(uv - aside).r, c.g, src_at(uv + aside).b);
    let roll = select(0.0, e.time * 0.5, v.moves == 1u);
    let line = 0.5 + 0.5 * cos((uv.y * v.lines + roll) * 6.2831853);
    return vec4f(rgb * mix(vec3f(1.0), v.tint.rgb, v.dark) * (1.0 - v.dark * line), c.a);
}
```

And a transition:

```wgsl
//! rustcut transition 1
//! id: anna-slide-over
//! name: Slide over
//! value: way  choice "Left" "Right"  name "Direction"

fn draw(uv: vec2f) -> vec4f {
    let side = select(1.0, -1.0, v.way == 1u);
    let at = uv - vec2f(side * (1.0 - now()), 0.0);
    return over(new_at(at) * inside(at, 1.0), old_at(uv));
}
```

## The lines at the top

They begin with `//!`. The first one says what it is and which version of these rules it follows, 1 is the only one so far.

| Line | |
|---|---|
| `id` | 3 to 64 small letters, figures, `-` or `_`. Projects know the effect by it, so never change it, and give a copy another one. |
| `name` | as it is called in the window |
| `words` | what else people may search for |
| `by`, `licence` | for people who read the file |
| `value` | something to set: its word in the shader, its kind, and then what differs from normal, see below. 32 at most. |
| `pass` | the name of a function. Without such a line it is `draw`. With several each gets what the one before made. 8 at most. |
| `room` | for effects that draw outside of the picture: `soft` when only text and the like spreads, `open` when everything does. Then a length, and how many times it is needed: `room: open size 3` |
| `ease` | transitions: `linear` or `smooth` |
| `shown` | transitions: the moment on the card, in percent |
| `picture` | transitions: `yes` lets people choose a picture, `src_at` is that one in the first pass |

| Kind of a value | In the shader | |
|---|---|---|
| `number` | `f32` | 0 to 1 when nothing else is said |
| `percent` | `f32`, 1 is 100 % | `max 150` |
| `length` | `f32`, `px(v.size)` makes pixels of it | in percent of the height of the video, so it looks the same in every size |
| `angle` | `f32` in degrees | |
| `point` | `vec2f`, `point(v.centre)` is the place in the picture | one can pull it in the player. `default 10 -20` is a little right of the middle and above it |
| `colour` | `vec4f` | `default #ff8800` |
| `switch` | `u32`, 0 or 1 | `default on` |
| `choice` | `u32`, counted from 0 | the names stand right behind it in quotes |

`min`, `max`, `step`, `default`, `unit "px"`, `name "Size"`, and `more` for values that few people need, they are folded away. A step is for the hand: between two keyframes there are all numbers, `round()` helps when that matters.

## The shader

It is [WGSL](https://www.w3.org/TR/WGSL/). `fn draw(uv: vec2f) -> vec4f` gets a place, from 0 to 1 over the picture, and gives the colour there. Red, green and blue are multiplied with alpha: `pure(c)` takes that away, multiply again at the end.

- `src_at(uv)` is the picture, or what the pass before made. `orig_at(uv)` is always the picture.
- `v.size` is a value as it is now, with its keyframes.
- `e.time` are the seconds since the clip began, `e.frame` its frames. The same frame has to look the same each time, so use only these for movement.
- `beyond_at(uv)` is the picture that goes on mirrored at its edges, for effects that move it. `since_hit(2.0)` goes from 0 to 1 twice a second, for what strikes and fades.
- `random(place, salt)`, `noise(p, salt)` and `clouds(p, salt)` for chance.
- In a transition `old_at(uv)` and `new_at(uv)` are the two pictures, and `now()` goes from 0 to 1. It has to begin as the old one and end as the new one.
- `pass: soften half` draws a pass at half the size, `pass: soften by size` so small that the length `size` is 16 pixels or less. That makes large blurs quick. The last pass is always at full size.

All helpers are at the top of [header.wgsl](../src/render/effects/header.wgsl) and, for transitions, of [this one](../src/render/transitions/header.wgsl). The effects in the same folders are good examples, their values are in [src/model/effects](../src/model/effects).

Masks, the mix with the original and the edges of the picture are done for you.

## A picture for the card

The card shows the effect on your video. To have another picture there while the mouse is somewhere else, put a `.png` or `.jpg` with the same name beside the file.

## What it can not do

A shader reads only the pictures it is given and writes only its own pixel. It reaches no files, no network and nothing else in memory. What could hang your graphics card is stopped:

- Each pixel has a budget, about 32,000 sums or 1,000 looks at the picture for all passes together. Copying an array costs as much as it is long. Loops end when the budget is used up, and rustcut says so when you save the file.
- With more than eight effects with loops from files over the whole picture at the same time, each further one gets less. Heavy ones stop earlier then, or are left out, and rustcut says so at the effect and after an export. Those without loops don't count much.
- 64 KB for the file, 16 KB for its variables.
- Each new version is tried by a second rustcut that nobody sees. When the driver hangs or crashes, only that one ends, and the effect is not used.

`rustcut effect file.wgsl` says the same in a terminal.

## In projects

A project has the effects it uses in it, so it looks the same on another computer and next year. When the same effect is in your folder and works, that one is used.

Effects that come with a project of somebody else do not run before you say yes to them, once for each. Until then their clips are shown without them. If the effect changes, rustcut asks again. Whoever gets your project is asked the same.

Think of it when an effect of somebody else may not be passed on.

Saved animations and saved sets of effects have the file in them too, and ask the same way. Those saved before 0.4.0-beta.9 only know the `id`: save them once more, or share them from the menu.
