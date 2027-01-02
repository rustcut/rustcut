# Recipes

How the common jobs are done here. If a recipe is wrong, fix the recipe too.

## Look before you write

| You need | It exists |
|---|---|
| change the project | `ed.edit()`, a drag: `ed.redo_drag(\|p\| ...)` |
| the selection, with groups | `ed.selected()`, only what was clicked: `ed.sel` |
| the clip at a frame, the one before it, a free place | `Track::at`, `before`, `free` |
| an edit for some clips, and its way off | `p.put_edit(&ids, edit, strength, every)`, `p.take_edit_off(&ids)`, other settings: `p.change_edit`. In the window `library::edits::put`, which looks for the beat first |
| a small picture of a project with videos, without reading any | `renderer.film_picture(&frames, &p, frame, size)` |
| play a part once and come back | `ed.play_part(from, to)` |
| put a clip somewhere | `Project::insert`, `overwrite`, `place` (first free track), `place_above` (text) |
| closest cut, marker or edge | `Project::snap` |
| frames, seconds, samples | `Fps::secs`, `sample`, `frame_of_sample`, `nearest` |
| how large a clip is across and down | `clip.scales(t)`, never `Param::Scale` alone. How much it is stretched: `clip.ratio(t)` |
| a value of a clip at a moment | `clip.get(Param::X, t)`, change it: `clip.anim(p).set(t, v)` which respects keyframes |
| which moment of its file a clip shows, and back | `clip.source_at(k, fps)`, `clip.moment(t, fps)`, `clip.frame_at(secs, fps)`, the part it uses: `clip.part(fps)` |
| the picture of its file a frame shows, and every use of one | `p.picture_at(clip, k)`, `p.uses_of(media, n)`, show it: `ed.source_open(media, Some(n))` |
| what is said, and where on the timeline | `p.transcript()`, the text of a word: `p.word(told.word)`. Cut words out: `without` finds the places, `p.cut_out` does it with all tracks that belong together. Say them elsewhere: `to_move`, `p.change_places` |
| find what was said in any file | `AllSaid::new(&p).find(typed)` gives every `Quote`, where it is heard: `Places::new(&p).of(&quote)`, both off the ui thread. Its sentence: `p.sentence_part(&quote)`, in the Source panel: `ed.source_show` |
| hide words under a beep, or take that back | `p.hide(&words, on)`, what is hidden of a sound: `media.hidden(sound, side)`. Whoever has to understand the sound calls `hide_nothing` on a copy |
| footage by what is seen in it | `footage_find(&Sought::Words(..))` or `Sought::Like(media, secs)`, off the ui thread, in all files that were looked through. In the window an `Answer` asks it: `answer.ask(ed, where it is, &what, calm)`, the picture of a moment: `ed.footage.picture` |
| how loud a clip is at one of its frames | `audio::level` |
| what a clip is called | `p.called(clip)`, its own name or that of its file |
| was this only cut, and what of it has to be encoded | `export::copy::why_not(p, set)`, quick, names the clip that is in the way. With a look into the files, off the ui thread: `copy::plan` |
| how long the video is, or the timeline | `p.duration()` is where playing and exporting end, with the last picture. `p.length()` has the rest of the music too, `p.end()` also what is switched off. What an export makes: `p.part(range)` |
| the project as one hears it | `p.ended()`: music that is longer than the video fades out |
| turn a clip around | `clip.turn_around()`, keyframes of the time are mirrored |
| things that are one stop for Tab, with arrows inside | `let from = reach::from(ui);` before, `reach::together(ui, from, first)` after. Tabs, `choice` and `grid` do it |
| arrows for something one pulls with the mouse | `reach::arrows(ui, &r, sideways, up)`: how far, ten with Shift. Many strokes are one undo by themselves |
| a name for screen readers | `r.widget_info(..)` beside every `ui.interact` that can be clicked. A whole row: `reach::called(ui, rect, name)`, instead of what the tooltip says: `reach::named`. `Row` and the rows of the settings do it |
| was it Enter and not the mouse | `widgets::by_key(&r)` |
| ask before something out of a project of a stranger runs | `widgets::trust`, the answer goes into the settings by the content: `effect_sum`, `ui/effect_files.rs` |
| write a project into any file | `p.packed()`, or its LUTs are lost |
| what the colour effects of a clip do, as a LUT | `render::grade_to_lut` |
| any value by its address, also one of an effect | `Slot`: `clip.get(slot, t)`, `clip.anim_at(slot)`, `clip.anim_mut(slot)`, all of an effect: `effect.slots()` |
| the text of a clip at a moment | `clip.style(t)`, never `Kind::Text` alone, its size and colours can have keyframes and its numbers can count. Places in the text of the clip are others then: `counted` in model/count.rs |
| the project while somebody writes on a text, with the animations of that text at rest | `preview::typing::written(ed)`, `clip.at_rest()` |
| the settings of a sound effect, of a strip or a clip | `Whose::effects`, a value of a strip that may have a line: `ed.strip_value`, `ed.set_strip` |
| a new effect, transition or sound effect somebody asked for | `ed.settings.defaults().effect(kind)`, `ed.new_turn(key)`, `defaults().sound(name)`: with what they have made the default. A clip that was just added and is selected: `ed.dress_new()` |
| background work | `ed.spawn(\|\| Msg::...)`, the answer arrives in `Editor::receive`. With numbers of clips or files in it: `ed.spawn_here`, it is dropped when another project is open by then |
| show a change in the player while the mouse is on it | `ed.try_on(&ids, \|clip\| ...)` in every frame, nothing is changed |
| an effect that goes by another track or a file | `VisualEffect::guide`, the shader gets that picture in the place of the mask in every pass but the last, `chain.given` |
| how a clip moves from one of its frames to the next | `moves_in` in render/renderer/mosh.rs, in blocks, found once in the background |
| an effect with values of its own as a card | an entry in `READY` (model/ready.rs), values that follow the beat too |
| what an effect does to a small picture | `renderer.effect_picture` |
| the picture of a card that plays under the mouse | `moving` in library/mod.rs keeps them, `time_for` makes them one after the other, `CARD` is their size |
| a window that shows how far a job is | `fetching::waiting`, with `time_left` and `guess` for how long it still takes |
| noise, or a pick that is the same on every computer | `Chance` |
| an easing backwards, the four sides of a crop | `ease.mirrored()`, `Param::CROP` |
| a new kind of card in the library | `Card::plus` for the click, a `put` that adds it without the panel, and a variant of `What` in ui/search.rs |
| effects as a clip of their own | `ed.add_layer(Clip::layer(fps, &effects), None)` at the playhead, one to drop somewhere: `Clip::layer` |
| tell the user | `ed.say("...")`, a problem: `ed.complain("...")` |
| a text on the screen, in every language | plain English and `tools/lang.py wrap`, see "A text on the screen" |
| a large file a tool needs, a model for example | an entry in `fetch::ALL`, `fetching::show(ed, ui, &item)` draws its button, bar and errors, `item.path()` is where it is once it is whole and right. Never fetch anything without that button |
| ask a web address for something small, with a secret in the header | `update::ask`, small files from it: `update::get`. Both use the proxy of the settings |
| the folder of a file, the way to it, a search over name, note and folders | `m.filed.folder`, `p.way_to(folder)`, `p.file_fits(m, words)`, the one that is open: `ed.open_folder()`, a file and what is chosen with it: `ed.those(m)` |
| the project as the player draws it, baked clips from their files | `ed.as_played(p)`, how far the file of one is: `ed.bake_stage(media)`. Never for an export |
| who has to be named for a video | `p.credits(timeline)`, `credit_text` |
| a small picture out of a file of a stranger | `packs::small_png`, it looks at the size before it makes room |
| something dragged from the library that is fetched when it is let go | `library::Far` as the payload |
| what somebody keeps in the library, with what they took from packs | `yours::list(ed)`, onto the timeline: `yours::put(ed, &kept, None)`, its picture: `yours::picture` |
| hear a sound that is in no project | `freesound::hear(ed, number, \|\| probe(..))`, and `ed.freesound.heard(number, ..)` in every picture that shows it |
| a file dialog | `ed.ask(Ask::...)` |
| point at a button in the tutorial | `tutorial::spot(ui, name, rect)` where it is drawn, those of the toolbar and the player do so already. A step of a course is data in `ui/tutorial/first.rs`, one of a short lesson a branch in `lessons.rs`, see [A course](#a-course) |
| what was copied last, here or in another program | `ui/paste.rs`: `look()`, never in the thread of the window. A kind of its own is a variant of `Copied` |
| a folder beside the project for files rustcut makes | `ed.beside("Name")`, before the first save it is the one for recordings |
| new clips over everything one sees at that time, on one track | `p.place_over(kind, clips)` |
| read the pictures of a file | `Spec::of(m, w, h)` is all of it from the beginning, `Spec::one_by_one` the same where a photo is one picture, what differs goes in front: `Spec { src_in: from, ..Spec::of(m, w, h) }` |
| a thread that looks through files in the background, with a model | `Works` and `Hand` in media/hand.rs start it, end it and say when it is broken, `threads()` is how many the network may take |
| start ffmpeg | `media::ffmpeg()`, a file to read: `media::open(&mut c, path)`, one that may hang: `media::within(c, most)` |
| move the playhead by hand, with its sound | `ed.scrub(frame)`, by a command that only goes there: `ed.seek` |
| play a few seconds of a clip to try something | `ed.listen_to(id)`, the playhead comes back |
| the gain of a clip | `clip.set_gain(db)`, what its effects learned moves along |
| write a sound file | `audio::write_sound(samples, folder, name)` |
| record a sound that has to fit to pictures | `tape.record_into(path, Some(zero))` with `zero` from `audio::wall()`, the computer's own sound: `listen(COMPUTER, ..)` |
| free space on a disk | `media::free_space(dir)`, a size for people: `size_name` |
| keep the computer awake | `export::Awake`, as long as it is held |
| end a program when rustcut crashes | `capture::together(&child)` on Windows, elsewhere let it write to a pipe |
| what would go to the speakers, on a machine without any | `RUSTCUT_HEAR=file` in a debug build: f32, two channels, silence included |
| captions from anywhere: a file, speech | `p.add_captions(name, cues, frame, like)`, all of them as they are seen: `p.captions(name)`, `ui/captions.rs` has the list |
| what a text clip says | `clip.words()`, `clip.write(text)` |
| when each of its words is said | `clip.spoken()`, also after somebody corrected the text |
| which words of a text are wrong, a field with lines under them and a menu | `ui/spelling.rs`: `lines`, `laid` as its layouter, then `menu` |
| the names and terms somebody has listed | `speech::Known::read(&ed.settings.words)`: `fix` writes them into what was heard, `has` says whether a word is one |
| what is said on the timeline, with times | `speech::listen(project, bank, order, progress)` |
| voice, drums, bass and the rest of a song | `audio::apart`, minutes the first time and then from the cache, not in the thread of the window. As files: `write_parts`, under the clip: `p.lay_apart` |
| several files that only work together in one download | `fetch::together(&items)`, `fetching::show_all(ed, ui, &items)` |
| let a voice of the computer read a text | `voices::read`, not in the thread of the window. On the timeline: `p.read_out`, the language of a text: `language_of` |
| markers, also those of clips | `Project::marks`, `mark_mut`, `remove_mark`, `chapters` |
| the cameras of a multicam clip, the one it shows, another one | `p.cameras(media)`, `p.camera_of(clip)`, `p.choose_camera(id, track, frame, cut)`, when one was running: `p.filmed(clip, track)` |
| what a compound clip shows | `p.inside_seen(media, clip.camera)`, `p.inside(media)` is all that lies in it |
| does the picture jump at a cut inside of one recording, where words were cut out | `p.jumps_at(track, i)`, `p.word_jumps()`. Do its two pictures fit for a morph cut: `ed.pictures_fit(clip)`, off the ui thread `renderer.morph_fit(p, clip)` |
| does a clip go on where the one before it ends | `p.goes_on(a, b)` |
| where recordings of one moment belong | `sync_all(sounds, first)` by what is heard, `media::timecode(path)` by the time of day |
| something in every timeline, not only the open one | `p.in_all_lines(\|p\| ...)`, only looking: `p.all_tracks()`, clips that use a file: `p.uses(media)` |
| can this lie in the open timeline | `p.refuses(media)`, `clip_from` and `replace` ask it themselves |
| is the file of a `Media` there | `ed.is_gone(m)`, looked up in the background. What failed with it is tried again by itself: `ed.try_again` |
| does a `Media` have a file | not when `m.is_line()`: no path to open, to probe or to look for |
| small pictures of a file or a timeline | `ed.strip_of(media)` |
| the small picture of a clip at one moment | `ed.tiles(clip)`, then `at(from, to, ..)`: the exact one once it is made, never one from outside of the clip when there is another |
| another take in a clip | `Project::choose_take`, `next_take`, and `Clip::with_take` to only look at it |
| another file in a clip | `Project::replace`, in a slot of a template `Project::fill`, which keeps the length |
| another song with everything on its beats | `Project::change_song` |
| do less on a weak computer | `light::now()`, never for what goes into a file or a project. `RUSTCUT_MEMORY=4096` in a debug build makes this one small |
| a picture in the window that nothing shines through | `theme::film`, what lies below it is not painted then |
| how strong a sound is at a moment, 0 to 1 | `bank.level(project, Hear, Tones, smooth, frame, wait)`, all tones: `levels`, the wave: `wave` |
| when something is hit in a part of the sound | `bank.ask(project, Ask::Hit(Hear, Tones, dB), frame, wait)`: how long ago, how strong. All around a frame: `hits_around`. The part where hits stand out most: `stands_out` |
| the sound a clip plays | `bank.sound(project, media, clip, wait)`, with its speed and repairs. A whole file: `bank.get(project, media, Heard::plain())` |
| where a clip is in its sound | `clip.sample_at(frames, fps)` |
| a value with everything that moves it | `Project::value(clip, slot, t, ears)`, the whole clip: `leads.live(p, clip, t)`, never `clip.get` for what is drawn or heard |
| the last and the next beat at a moment | `Project::beat_around(hear, every, t)` |
| the pieces of a clip that was cut, and the one at a frame | `Project::family(clip.family())`, `Project::lead` |
| how a text looks, to give it to others | `p.look_of(id)`, `p.put_look(ids, look, place)`, saved ones: `saved::all::<TextLook>`, a new text with it: `p.look_from(look)` |
| other words in a text | `clip.write(text)` or `style.write(text)`, never `style.text = ..`: words with a colour or size of their own keep it. For a field: `picked::typed`, then `picked::see` |
| another look for a text, its words stay | `style.look_like(&new)`, one thing for the chosen words or for all: `style.give(part, ..)`, which words are chosen: `picked::now(ed)` |
| more around the letters of a text, a gradient or a picture in them | `TextStyle::dress`, see model/dress.rs |
| a box, a bubble or a stroke behind a text | the colour is `TextStyle::back`, the form `TextStyle::behind`: `Behind::BUBBLE` and others in model/text_back.rs, render/text/back.rs draws them |
| where a letter of a bent text or a column stands | everything is laid out in lines, `Way` in render/text/way.rs brings places in lines to the picture. How far a letter is turned: `Letters::turns`, `Unit::lies` |
| a font from a file, those a project asks for | `font_files()`, `p.font_names()`, whoever keeps pictures of texts asks `font_files_changed()` |
| something users save under a name and share | `ui/saved.rs`: a `Saved` with a folder and a check, then `all`, `field`, `menu` |
| every sound like one | `Alike::new(pcm)`, then `near` and `exact` for what somebody points at, `find`, and `border` for where to stop |
| put many markers at once | `p.put_found(clip, name, colour, seconds of the file)`, those of a search are no chapters. Where they are: `mark_frames(name)` |
| beats on the timeline | `Project::beats(clip)`, `beat_frames(ids, every)`, both follow trims and speed |
| Fourier transform, spectrum, picture of it | `audio/spectrum.rs`: `Fft`, `Looker`, `each` for many at once, `spectrogram` |
| a background job that changes something at the end | `Msg::Do(Box::new(move \|ed\| ...))`, it waits until a drag is over |
| another window of the system | `ctx.show_viewport_immediate`, and `workspace::ready_for` right before it, or it ends rustcut when something is rendered meanwhile. A panel in one: `ed.float_panel` |
| open a panel from a command | `ed.show_panel = Some(Panel::...)` |
| something a knob or a fader of a device can turn | a variant of `Value` in ui/devices/bind.rs, and its place from 0 to 1 in turn.rs. Commands need nothing, every `Action` can be learnt |
| export something | `export::Settings::new(p, path, format)` and what differs, then `export::run`. The end is in `Progress::end` |
| start an export as the window does, after those that are on their way | `begin(ed, &mut st, &project, files)` in ui/export/queue.rs |
| what a goal sets for a project, and another goal | `Goal::set` in ui/export/goal.rs, its line `line` in list.rs |
| a file that may not get larger than this | `Settings::most` with `rate_for` for the bitrate, it is made once more when it does |
| a wide project for a phone | `p.stand_up(size, whole)`, as a timeline of its own: `p.upright_copy` |
| a file into the clipboard | `ui::export::copy_file(path)` |
| tell something about a finished export | `prog.note(..)`, all of them are shown |
| write a file that every window writes | `ui/shared.rs`: `Was::now` after reading, `was.save` |
| write a file safely | `model::replace_file`, words for an error: `model::plain(&e)` |
| a name of a clip, file or project on screen | `widgets::elide`, or `widgets::seen(name)` for a label: words from right to left come out in their order |
| a letter in the window that our fonts do not have | nothing to do, `theme.rs` finds one (`Others`) |
| show what a click in the library did | a transition: `ed.show_turn(clip)`, something on clips: `ed.go_see(&ids)` |
| buttons, switches, choices, sliders, lists, windows, empty states, icons, tabs, cards | `ui/widgets`, the list is in UI.md under "Look" |
| where a clip in space is on the canvas | `placed` as for any clip, the camera is in it. The camera itself: `eye(p, frame, canvas, leads)`, a point: `eye.see(p)`, back from a pixel to a plane: `eye.meet` |
| where a followed thing is in the picture of a clip | `p.traced(clip, trace, t)`, four corners. Its middle, size and turn: `about_quad`. Let a clip go with it: `renderer.follow_thing` |
| another size of the canvas | `p.set_canvas(size)`, never `p.w` alone: masks and effects on videos stay as they are on their picture |
| start following something from code, like a detector of faces would | `ed.mark_thing(clip, corners, flat, Then::Nothing)`, without a window `media::follow_thing(media, &Chase { mark, .. }, &watch)` |
| where it stands in the world | `stands_in_space(p, clip, frame, leads)`, with leads from `leads_with(p, clip, Some(clip.family()))` |
| where a new shot begins in a file | `media::scene_changes(media, part, go)`, seconds of the file, exact also at a variable rate. Cut a clip there: `p.cut_at_scenes(id, &seconds)` |
| the lively moments of a long file | `media::liveliness(media, part, &go)` measures it as a stream, `Heat::new` compares it with itself, `heat.pick(many, secs)` chooses. Clips, markers or timelines of them: `p.highlights_in_a_row`, `mark_highlights`, `highlights_apart` |
| a first cut out of footage and a song | `media::survey(files, &go)` measures, `audio::tune_of(samples, beats)` says how loud the song is where and `tune.drop()` where it lets go, `p.rough_cut(..)` makes a timeline of it. In the window `ed.rough_cut()`, which keeps what was measured |
| how bright, sharp, shaky and lively a file is from moment to moment | `Footage` from the same `media::survey` |
| what a sound could go with in a clip, and when it is at its fastest | `p.moments(id)` |
| what kind of sound a file is: length, peak, rise, noise or tone, loudness | `audio::traits(samples)`, does it suit: `Wants::Hit.fits(name, &traits)` |
| a whoosh, hit, riser or click without a file | `audio::MADE_SOUNDS` |
| a sound whose peak is on a frame, together with a clip | `p.add_fitting(media, peak, at, gain, clip)` |
| a few seconds of the sound of a long file at once, without decoding all of it | `media::sound_part` |
| the line around a thing that was clicked on | `media::thing_at`, None until it was looked at. Everything the project needs: `render::things_in`, for `things_wanted` in the window and `things_finish` before an export. In a mask that is ready to be drawn it is in `MaskNow::rings` |
| what the mouse and the keys did in a recording, and a zoom, a spot or labels from it | `p.hands(clip)`, `p.aid(id, Aid::Zoom, on, 1.8)`, is it there: `p.has_aid(clip, aid)` |
| who is in the picture of a file | `media::people_at`, which part of it a clip shows: `track.part_shown`. The window asks for the whole project once per picture (`people_wanted`), an export finishes all of it before it draws (`people_finish`). In tests bright things are people, nothing has to be fetched |
| rows of the details panel | `ui/inspector`: `Sel` for several clips at once, `row::group` for a heading, `row::show` for a value of any kind with its keys, `Row` |
| an easing picker | `inspector_animation::ease_button` |
| colours, sizes, icons | `ui/theme.rs`, never write a colour in a panel |

## A text on the screen

Write plain English, as before: `ui.label("Split")`, `format!("{n} clips")`. Then

```
tools/lang.py wrap     # puts t!( ) and tf!( ) around it: ui.label(t!("Split")), tf!("{n} clips")
tools/lang.py add      # puts it into lang/*.po, without a translation
```

and write the translation into `lang/ru.po`. A text without one is shown in English and breaks nothing, but `tools/check.sh` says so. `tools/lang.py check` alone says it at once and needs no build.

- The English text is the key. Change it and its translation is gone, `add` prints the old one.
- `t!( )` takes any text of rustcut, also one out of a table: `t!(kind.name)`. Names in tables (effects, looks, commands) and everything a function returns as `&'static str` stay English until they are drawn, because we compare and save them. Our widgets (`row`, `group`, `choice`, `tabs`, `ed.say` and the others in `INSIDE` of tools/lang.py) translate what they get.
- **What somebody typed is never translated:** names of clips, files and markers go without `t!`. What rustcut named by itself ("Video 2") is saved in English, `lang::given(name)` shows it, `p.shown(clip)` and `media.shown()` do so for clips and files.
- **Nothing that is saved, compared or given to ffmpeg** may go through `t!` or `tf!`: numbers get a comma there. A comment `// stays English` above an item keeps `wrap` away from it.
- One sentence is one text. Do not put it together from words, and never add an "s": `if n == 1 { t!("1 clip") } else { tf!("{n} clips") }`. Between two values of a pattern has to stand something.
- The same word for two things: `lang::text_in("page", "Cut")`, in the file `msgctxt "page"`. Values of a list have the name of their setting as context.
- Searching: `lang::fits(typed, &[name, words])` finds it in both languages.
- `cargo test everything_is_translated` goes through the window in Russian and lists what is still English. `cargo test everything_in_russian -- --ignored --nocapture` also lists what does not fit, `STEP=40` with all hints, `WIDE=1100 HIGH=650` in another size.
- `SPEAK=ru tools/shot.sh ...` takes pictures in Russian.

- Words of rustcut in a sentence, `tf!("Changed {what} of {of}", what = t!(name))`: give each a name, the translation bends them, see below. The code knows nothing about that.
- Tests begin in English. `RUSTCUT_TEST_RU=1` lets them begin in Russian: what fails then compares an English word, or is a real fault.

**A sentence belongs to its language.** It does not have to follow the English one: say it in another order, in two sentences, with other words. What a translation can do without touching the code:

| in `msgstr` | |
|---|---|
| `{n}`, `{1}`, `{2}` | the values, in any order and more than once. `{1}` is the first of those that have no name in English |
| `{n\|клип\|клипа\|клипов}` | the word that goes with the number, in the forms that `ALL` in src/lang.rs says for the language |
| `громкость{=ж\|чего:громкости}` | behind a word that others put into sentences: of which kind it is, and how it is after a question. Nobody sees that part. The signs are yours, they only have to be the same in the file |
| `{what:чего}` | the word as it is after that question |
| `{what\|ж:Изменена\|м:Изменён\|Изменено:}` | what goes with the kind of the word, the last one is for all others. What somebody typed has no kind and is never bent, so quotes or a colon have to do there |
| `...{=}` at the end | on purpose without one of the values. `{=}` alone: say nothing here |

**Correcting a translation** needs no programming: `lang/ru.po` is a list of `msgid "English"` and `msgstr "Russian"`, any text editor or [Poedit](https://poedit.net) opens it. The top of the file explains `{n}`. A line that starts with `#.` above a text says where it is seen, add one when it was not clear. Which words we use is in [lang/ru.md](lang/ru.md), how the English sounds in [lang/en.md](lang/en.md).

**Another language** is one file and one line: copy `lang/ru.po` to `lang/de.po`, empty or translate what is behind `msgstr`, and add a line to `ALL` in src/lang.rs with its code, its name, how it counts (`two` like English, `slavic` like Russian) and what stands before the decimals. The settings and the language of the system know it then. `tools/emoji.sh` makes the names of the emoji.

**Somebody worked on a branch without this and it was merged here:** run `git show next:tools/lang.py > /tmp/lang.py`, put it into the branch as tools/lang.py, `tools/lang.py wrap`, `cargo fmt`, commit, and merge then. Both sides have the same `t!( )` in the same places and git sees no conflict there.

## A course

A course is a list of parts with steps in `ui/tutorial/first.rs`, nothing in it is code. `course.rs` has the words it can use.

- A step has `lines`. The first one whose `until` is not true yet is said, and the step is over when none is left. So a step with two lines is right for everybody, also for those who did the first half already or take it back.
- `at` is what the bubble points at, `to` where it has to be dragged, `lit` the cards of the library to choose from, `see` the panels that stay bright. `Next` is for something to read, `Watched` for what the window shows by itself.
- `skip` does what the lines ask for. It is used for whoever skips the step and for whoever comes back later, so everything a later step needs has to be in there. `gives` is done for everybody.
- `needs` is what must be there. When it is not, the bubble offers undo or redo instead.
- `view` sets the playhead, the scale, the open tab and the selection when a step begins.
- `key` is what the settings remember the place by, so do not rename it.
- Then a line in `LESSONS` and the Russian texts. `app/walk/tutorial_tests.rs` goes through the first course with the mouse, in four sizes of the window and both languages, and messes up every step in fourteen ways, a third of them each time and all with `RUSTCUT_ALL=1`, which takes four minutes. Have it do the same with yours.

How it should sound: [lang/en.md](lang/en.md).

## A new value on a clip

1. Can it have keyframes? Then it is a `Param` (model/param.rs) or an effect value, not a field. Splitting, trimming, speed, copying and the keyframes panel then work by themselves.
2. Otherwise a field on `Clip` with `#[serde(default)]`, and its default in `Clip::new`.
3. Something else can move a `Param` or an effect value too, a right click offers it by itself. Read it with `leads.live` or `Project::value`.
4. Limits in `Project::check` (model/file.rs), project files come from strangers. A list gets a line in model/limits.rs.
5. What happens to it when the clip is split, trimmed, frozen, detached, sped up, or the frame rate changes? Look at model/edit.rs and `Project::set_fps`.
6. Use it in the renderer or mixer, never only in the preview.
   Should it go along when settings are pasted? A `Part` in ui/inspector/attributes.rs has it, or gets a tick of its own.
7. A control in the details panel, a mark on the clip in the timeline if it changes what one sees.
8. A word for it in `what` (model/words.rs), or the history only says "Changed settings of ...".
9. A test in the folder where the logic is. Is there a new edit? Add it to `model/fuzz.rs`, which finds what nobody thinks of.

## A new effect

Two things, nothing else: an entry in a table and a shader. Tests read the shaders from the source folder, so trying a change needs no build. Panels, keyframes, saving, previews and the tests find it by themselves.

1. The entry, in the file of its group in `src/model/effects/`. A new group is a new file there and a line in `mod.rs`.

```rust
EffectKind {
    key: "posterise",                     // in projects and the name of the shader file, never changes
    name: "Posterise",
    group: GROUP,
    search: "poster colours steps cartoon",
    values: &[Value::number("steps", "Steps", 2.0, 32.0, 6.0)],
    passes: &[full("steps_of")],          // functions in the shader, one after the other
    room: Room::No,
    shader: include_str!("../../render/effects/posterise.wgsl"),
},
```

2. `src/render/effects/posterise.wgsl`:

```wgsl
fn steps_of(uv: vec2f) -> vec4f {
    let c = src_at(uv);
    let n = round(v.steps) - 1.0;
    return vec4f(round(pure(c) * n) / n * c.a, c.a);
}
```

- `v.<key>` is the value now, keyframes included: `f32`, `vec2f` for a point (`point(v.centre)` makes uv of it), `vec4f` for a colour, `u32` for a switch or choice. Keys are WGSL names, so not `from` or `loop`.
- `src_at(uv)` is the picture from the pass before, `orig_at(uv)` what the effect was given. All helpers are at the top of `effects/header.wgsl`.
- Colours are multiplied with their alpha. Use `pure(c)` for anything that bends brightness, and multiply again.
- **Lengths** are made with `Value::length`, a part of the canvas height, and become pixels with `px(v.radius)`. Never use a number of pixels: the preview is smaller than the export.
- **Something that looks around further than 16 pixels** wants `by("name", "radius")`: the pass draws on a smaller picture, so 33 samples are always enough. blur.wgsl shows it. The last pass is always at full size.
- **How far it looks** goes into `EffectNow::reach`, when it does not need the whole picture. Without a line there a clip gets softer when it is zoomed in far. `a_clip_zoomed_in_far_stays_sharp` tries it.
- **Something that draws outside the picture** needs `Room`. `Soft`: a full video keeps its edges and only transparent things spread (blur). `Open`: everything spreads (shadow).
- **Something that moves the picture** looks with `beyond_at(uv)`: a full video goes on mirrored at its edges, a text just ends.
- **Something that strikes** has a value `hits`, how often a second, and `since_hit(v.hits)` says how long ago the last one was, from 0 to 1. At 0 it stays as strong as it is set, for keys and the beat. Three a second at most by default: more light that comes and goes can cause a seizure, `nothing_flashes_too_often_by_itself` counts it.
- An effect whose `amount` at 0 leaves the picture alone goes into `EffectNow::idle`, then it is not drawn at all.
- **Something random** uses `random(cell, salt)` or `noise(p, salt)`, with `e.frame` in the salt when it moves. `e.time` is in seconds. Never `fract(sin(...))`, every graphics card has its own idea of it.
- For DirectX: `textureSampleLevel` only (the helpers do), and loops with a fixed end of 64 at most.
- `lit(c, light)` adds light to a colour, `burnt(rgb)` lets too much of it turn white instead of another colour. `seen_from(uv, v.centre)` is the distance to a point in canvas heights.
- `Value::tint` is a push towards a colour on a wheel, `tint(v.<key>)` makes red, green and blue of it. `Value::curve` is a curve one draws, the shader gets a function `curve_<key>(x)`. The panel needs something to draw them with, `ui/inspector/grading.rs` has a wheel and a graph.
- An effect of the group Colour looks at one pixel at a time and does nothing while all its values are untouched. Then it is not drawn, its card in the library needs an `example` (ui/library/effects.rs) and the tests a value in `touch` (render/grade_tests.rs).
- `Value::...more()` folds a value away that few people need.
- Mixing with the original, masks and the edge of a video are done for you after the last pass.

To try something quickly, write it as a file first: [EFFECTS.md](EFFECTS.md). The window shows it whenever it is saved, and the shader can move into the program as it is.

3. `tools/remote.sh "SHEET=~/some-photo.jpg cargo test sheet_of -- --ignored"` draws it on a full picture, a small turned one and a text, `ONLY="posterise steps=3"` with other values. Look at `shots/effects-posterise.png` at full size: the default has to look good at once.

`SHEET="a.mp4 b.mp4" AT="0 10 25" cargo test moments_of_effects -- --ignored` draws three moments on several videos into `shots/moments-*.png`, `ONLY="shake hits=2;neon+glitch"` these.

The test `effects` checks every entry: does something, the same twice, alike at 360 and 1080 lines, halves at half the mix, gone at 0.

## A new transition

The same two things: an entry in `src/model/effects/transition.rs` and `src/render/transitions/<key without to_>.wgsl`. Its key begins with `to_`, no effect may have the same.

```wgsl
fn wipe(uv: vec2f) -> vec4f {
    return cross(old_at(uv), new_at(uv), step(uv.x, now()));
}
```

- `old_at(uv)` and `new_at(uv)` are the finished pictures of both sides, as large as the canvas and clear where nothing is. `now()` is how far it is with its easing, `clock()` without, `middle()` is 0 at both ends and 1 in the middle. For pictures that stand in space `hit` and `sheet`, with `backdrop` behind them. The rest is in `transitions/header.wgsl` and in the header of the effects.
- It has to begin as the old picture and end as the new one. Mix with `cross`, not `over`: under a text the old one would stay until the last frame and then jump away.
- `by("name", "radius")` makes the picture smaller for `radius * middle()`, so use that length in the shader too.
- `picture: true` lets the user choose a file that `src_at` shows in the first pass, `e.solid` is 1 when there is one.
- Length, place on the cut, easing, the details panel, the card in the library, preview and export come by themselves.

`SHEET=one.mp4 NEXT=other.mp4 cargo test sheet_of_transitions -- --ignored` draws six moments of each into `shots/turn-*.png`. Test programs read the shaders from the source folder, so after a change in a shader run the same program again, nothing has to be built.

`Track::showing(frame)` says what is seen at a frame and how far a transition is, `around(i)` how many frames it takes on both sides of the cut. Never compute that from `Trans::len`: a short clip has room for less.

## A new look

One entry in `model/looks.rs`: effects that exist, with the values that differ from their defaults. Mix is not among them, it is the strength of the look. `tools/remote.sh "SHEET='dark.mp4 bright.mp4' ONLY=noir cargo test sheet_of_looks -- --ignored"` draws it. Look at faces, skies, a dark shot and a bright one, and leave it out when it is hard to tell from another.

## A new edit

One entry in `Edit::ALL` (model/edits.rs): a function that puts ordinary effects, values that follow the beat, keys, animations and a speed on a clip. `m.effect`, `m.beat`, `m.bass`, `m.at_hits`, `m.ends`, `m.pace` and `m.motion` mark what they add, so taking it off needs no code. Amounts are those at 100 %, times `m.s`.

- Move the picture with the effect `move` ("Zoom and shake") and not with values of the clip: it goes on mirrored at its edges, so there is never a black one, and it works on adjustment layers. `no_edit_shows_a_black_edge` tries every frame.
- `m.pace` says how fast at which second of the clip. What is slow is made up for by what is quick, so the clip shows the same part of its file in the same time, and its neighbours stay where they are.
- `SHEET="one.mp4 other.mp4" cargo test sheet_of_edits -- --ignored` draws twelve moments of each into `shots/edit-*.png`, `ONLY=phonk` one, `TALL=1` upright, `STRONG=2`. Use real footage, on colour bars everything looks alike.

`FOOTAGE="one.mp4 other.mp4" cargo test moshes_on_footage -- --ignored` draws a datamosh cut beside a file whose key frame ffmpeg took out.

`sheet_of_animations` does the same for the ready-made animations, `NEW=1` for the last ones.

## A new material

A material is an effect that is given no picture: a line in `MATERIALS` (model/material.rs, its key starts with "mat_"), a shader in `render/materials/` with `fn made(uv) -> vec4f`, and at least one entry in `MATERIAL_PRESETS`, which is what people see. `top` says whether a click puts it over the video or behind it.

- The shader has everything of `effects/header.wgsl` except a picture, and `materials/common.wgsl`: `spot(uv)` is the place in canvas heights, `cover(distance)` a smooth edge, `ink(colour, how much)`, figures, noise, Oklab.
- It moves by `e.time` only, so the same frame is always the same picture. Random things have a value `variation`, not the id of the clip: the card shows what one gets.
- `cargo test material_sheet -- --ignored --nocapture` draws all of them in 16:9 and 9:16 into `shots/` and says how long each takes, `ONLY=stars` only one.
- Backgrounds under the main track lie on tracks with `under`. `of_kind` leaves those out, so its first one is still the main track, `Project::under` has them.

## A new shape

One entry in `SHAPE_PRESETS` (model/shape.rs): a form, its size, what differs from the defaults, and for a path its points in a box from -0.5 to 0.5. `line: true` when it goes from one place to another, then the mouse draws it from its first point to its last. `cargo test shape_sheet -- --ignored` draws all of them into `shots/shapes.png`, `ONLY=Star` one.

- A new form is a variant of `Form` with its nodes (model/mask.rs). Values only it has go into `VALUES` and `known`, then sliders, keys and saving come by themselves. Masks can use it too, once it is in `Form::ALL`.
- The look (`SHAPES`) and the outline are found under the id `SHAPE`: `Slot::Effect(SHAPE, ..)`, `Slot::Mask((SHAPE, 1), ..)`. After changing the points call `clip.settle_outline`, it keeps everything else where it is.
- Emoji: `tools/emoji.sh` gets a new font and makes the list. A layout is one entry in `LAYOUTS` (ui/layouts.rs).

## A new template

One entry in `READY` (template/ready.rs): a song as a list of bars, and a function that puts clips on it, in beats. `m.main` for the main track, `m.over` for everything above it, `m.slot` is a place for a picture, `m.text(.., &sample("Words"), ..)` a text to change. `cargo test sheet_of_ready -- --ignored`, `ONLY=trailer` one, `RUSTCUT_FOOTAGE=folder` filled, writes pictures and song into `shots/`. A name in the table needs a translation, so do the words.

## A new ready title

One entry in `TITLES` (ui/library/titles.rs) and a function that puts its clips together: `m.text(..)` around a middle, `m.line(..)` from a place to the right, `m.bar(..)`. Places are parts of the canvas, sizes those of a text in 16:9, they get smaller on a narrow one by themselves. Words go through `sample("...")`, so they are in the language of the window. `cargo test title_sheet -- --ignored` draws five moments of each into `shots/`, `ONLY=chat` one, `SIZE=1080x1920` on another canvas, `SPEAK=ru` in Russian. `titles_fit_every_shape_of_a_video` tries four shapes in every language.

## A new camera move, light or scene in space

One entry in `SPACE_PRESETS` (model/space.rs). A camera move is a list of values with where they begin and end. `cargo test space_cards -- --ignored` draws every card large into `shots/`, at three moments, `ONLY=floor` some of them. A new value of a camera or a light goes into `STAGES`, sliders, keys and saving come by themselves, render/space.rs (`eye`) or renderer/deep.rs (`lamps`) reads it.

## A new look for something thick

One entry in `SOLID_PRESETS` (model/solid.rs), only what differs from the defaults in `SOLID`. `cargo test sheet_of_solids -- --ignored` draws each from three sides into `shots/`, `ONLY=gold` one, `ROOM=1` on a light background. A new material is a word at the end of `STUFFS` and a branch in `seen` (render/solid.wgsl).

## A new sound effect

1. Its settings as a table with `settings!` in model/sound_effect.rs, a variant in `Fx`, a line in `every!` with name and hint, a place in `GROUPS`, a few `presets`. New settings of an effect that exists go to the end of its table.
2. A struct with `new(&settings, at)` and `run(&settings, levels, chunk)` in the file of `audio/` it belongs to, and a line in `dsps!` (audio/stage.rs). It gets one pair of speakers at a time. If it holds the sound back, by whole chunks only, say so in `late`.
   Chance comes from the sample number it is given (`chance(at, kind)` in audio/tape.rs), never from a counter: the player begins anywhere. One that sounds by itself says so in `Fx::speaks`.
3. A test in audio/tests/effects.rs with a number it has to reach. `every_effect_survives_every_setting` tries the ends of all sliders by itself.
4. A picture in ui/mixer/pictures.rs if one helps. Sliders, keys, saving, limits, presets, clips and tracks come for free.

`cargo test examples -- --ignored` writes sounds to listen to into `shots/`.

## A new command

Add it to `Action` (ui/actions.rs): the enum, `ALL`, `info()` with name and key, `act()`. It then has a key (empty for rare commands that have a menu entry), can be rebound, is found by the search, and `keys` tests that no two share one. What people from other editors call it goes into `words()`. Buttons and menus call `ed.act(...)`, tooltips use `ed.key(a)`, the key that does it in the panel in use. If a panel needs keys for itself, look how `source_focus` and the keyframes panel take them first.

## A new tool for assistants

First ask whether a step of `edit` does it: every tool makes the others harder to choose. A step is a variant of `Step` in mcp/edit.rs with its branch in `one`, its name in `STEPS` and a line in `ABOUT`, and `random_steps_leave_a_sound_project` should throw it too. What it can not do it says in a sentence one can act on: what is there instead, and from where to where. Names of clips, files and everything else that somebody wrote go through `quote`. `tools/mcp.py target/debug/rustcut mcp FILE` calls tools by hand, and then let a small model do it: what it gets wrong twice is a fault of the description.

## A new panel

Add it to `Panel` in ui/workspace.rs, and to the pages where it belongs. `pub fn show(ed: &mut Editor, ui: &mut Ui)`, view state in a struct on `Editor` with `Default`. It has to work from 240 x 160 up. When empty it says in one sentence what to do.

## A new setting

What makes rustcut easier to see or to use without a mouse stands under "Easier to use". A field in ui/settings/mod.rs with a default, a `row` in window.rs with words people would search for. It is saved when the window closes. The search finds it by its row, other words for it go into `SETTINGS` in ui/search.rs.

## Saved things

`#[serde(default)]` on every new field. Never rename or remove a variant that older files may hold. Unknown things from newer versions are kept, not dropped. Limits in `check`. A test loads an old file.

## Tests

- There are two test programs, one for `src/ui` and one for everything below. `cargo test NAME` looks in both, `cargo test --lib NAME` builds only the lower one and `cargo test --bin rustcut NAME` only what the window needs. Not with `-p rustcut`: `crates/testing` switches on the feature `testing`, and `cargo test` has to see it.
- Below the window, what a test needs in the code is `#[cfg(feature = "testing")]` when the tests of the window need it too: a helper others call, a stand-in, a switch that keeps a test away from the real computer. `cfg(test)` is only on while the library tests itself. In `src/ui` it is `cfg(test)` as everywhere.
- What the window uses of a folder below has to be `pub`. Then nobody warns when it is not used any more, so look yourself.
- `media::tests::dir("name")` gives a folder, `make(args, out)` runs ffmpeg, `counter(fps, n)` is a video whose grey tells its frame number: `16 + 2 * n`.
- `export::tests::put` places a file on a track, `go` exports a project.
- A strange file from a user, or a new thing one can do to a clip: a `Recipe` or a `changed(..)` in `src/ui/agree_tests.rs`. Player, small copy, small pictures, wave, scopes, export and saved picture then have to agree about it.
- On the build machine everything runs with the ffmpeg 9.1 that rustcut ships. Its own, `/usr/bin/ffmpeg`, is 6.1 and reads some files differently, as that of a person with a Linux of their own may.
- `render/tests.rs` draws a frame and compares pixels, `audio/tests.rs` has a `Studio` with computed tones and `level()`.
- Prefer a number that must come out over "it does not crash". Make the test fail once on purpose.
- On the build machine `cargo` waits in line with everybody else (tools/queue/cargo), also behind `timeout`. The time it waits counts for the `timeout`.
- Things in the background: flush or wait for them. The build machine is busy, never test for speed without a wide margin.

## Looking at it

```
tools/remote.sh "tools/shot.sh after ~/rustcut/media/demo.rustcut <<'X'
press 'Add text'; shot clicked
xdotool mousemove 700 600 mousedown 1
for x in 720 760 800; do xdotool mousemove \$x 600; sleep 0.15; done
xdotool mouseup 1; sleep 0.5
X"
```

`press 'Add text'` clicks a button by its name, in single quotes as the double ones around it all take others away, instead of guessing where it is, also one that only shows a sign. `press NAME 2 3` takes the second one of that name with the right mouse button, `point NAME` only goes there, `names` prints everything that has one. When nothing has that name the picture is taken, all names are printed and it ends. Clips are found by their titles, names count from the top left. For keys, edges of clips and drags it still needs coordinates.

The window is 1600 x 900, pictures land in `shots/` here. Drags need several small moves with pauses, a jump is not a drag. Read the picture at full size. Put two states below each other with `convert a.png b.png -crop 1600x350+0+550 +repage -append both.png`. There is no window manager and no sound card there, file dialogs do not work. Files are dropped with `python3 tools/drop.py x y file...`, and `python3 tools/copy.py image/png=a.png &` copies something as another program would.

## What a screen reader hears

`tools/remote.sh "xvfb-run -a dbus-run-session -- tools/reader.py target/debug/rustcut ~/rustcut/media/demo.rustcut"` starts the real program with the interface of Linux for screen readers, and prints every thing with its role, name and value. `--press 'Name'` before the program presses something. The tests of the window fail for anything one can click without a name, so this is only for how it sounds as a whole.

## Recording the screen

The virtual screen of `shot.sh` can be recorded like any other, `RUSTCUT_TEST_MIC=1` and `RUSTCUT_TEST_CAM=1` with a microphone and a webcam called "Test signal", `RUSTCUT_TEST_CAM=none` and `broken` for what the panel says then. There is no sound server, so switch "Computer" off. How far pictures and sound are apart says `cargo test picture_and_sound -- --nocapture`, how far the notes of the mouse are from the picture `xvfb-run -a -s "-screen 0 640x360x24" cargo test capture::tests::notes -- --ignored --nocapture`. Hold a button for 60 ms with xdotool, its own click is quicker than any finger and is missed.

Wayland: `tools/remote.sh 'tools/wayland.sh name' <<'X' ... X` is `shot.sh` inside of a real GNOME without a screen, with its own portal and PipeWire, out of packages that are unpacked into a folder and mounted for this one program. Its top tells what else the steps can do: `ask` waits for the question of the desktop, `share` says yes. What the portal and PipeWire say stands in `shots/wayland/`. The tests in `capture/cast/tests.rs` play the desktop themselves and need none of it. sway gives no pictures there, its portal wants a graphics card. Not tried: KDE, more than one screen, a really turned one (sway and Hyprland leave turning to us, `upright` in capture/cast/pipewire.rs), a screen with HDR, and a desktop that shows things larger.

Mac: `the_screen_of_a_mac` records screens and a window at GitHub when that machine may, and writes lines with SCREEN into the log. Somebody with a Mac looks at: the question of macOS at the first recording and after an update, a window that is moved and made larger while it is recorded, the spot on the mouse, and the sound of the computer.

Nobody here has a Windows. `the_screen_of_windows` records two seconds on the machines at GitHub and writes lines with SCREEN into the log, and "Check this computer" tries every way for a second. Somebody with a Windows looks at: the picture in the panel while it records, the small red window (it must not be in the video), the key from inside a game, and whether a click in the video is heard when it is seen.

## Speech

`tools/remote.sh tools/speech.sh` builds the engine for Windows and Linux into `~/rustcut/speech-small`, `package.sh` takes it from there. A development build finds it with `RUSTCUT_SPEECH=~/rustcut/speech-small/linux/rustcut-speech`. No test needs it but `really_listens` in src/speech/tests.rs, which says what it wants to know. The others go by what the engine wrote down once.

## The download for Linux

`tools/remote.sh tools/ffmpeg.sh linux` builds our ffmpeg into `~/rustcut/ffmpeg-small-linux`, and `package.sh` puts it beside rustcut. The tests at GitHub take theirs from the release `ffmpeg-small`, so a new one has to go there too. That, rustcut and the engine for speech are linked with `tools/zig.sh`, so they start from glibc 2.28 on. `fits_old` in there stops all three when a file asks for a newer one, for a library that not everybody has, or names a folder of the build machine. A development build has no ffmpeg beside it and takes the one of the system.

## The Mac

There is none here, so a machine at GitHub stands in (`.github/workflows/mac.yml`, `gh workflow run mac.yml`). It builds our ffmpeg once and keeps it, makes the package with `tools/package-mac.sh`, runs all tests with that ffmpeg, and then `tools/try-mac.sh` uses the package with the mouse. Its pictures are the artifact `shots`, the package is the artifact `package`.

Mistakes in the types show up without it: `tools/remote.sh "cargo check --tests --target aarch64-apple-darwin --target-dir target/mac"`. What only a Mac needs is in `ui/mac.rs`. In texts for people use `keys::CTRL` and `keys::ALT`, there they are called Cmd and Option.

## Gamepads and MIDI without any

A debug build reads pretended devices from a file or pipe, one line for each thing that happens, see src/devices/pretend.rs:

```
tools/remote.sh "mkfifo /tmp/rustcut-<yours>-dev; RUSTCUT_DEVICES=/tmp/rustcut-<yours>-dev tools/shot.sh name project <<'X'
exec 7> /tmp/rustcut-<yours>-dev
echo 'came 1 pad Xbox' >&7; echo 'came 2 midi nanoKONTROL2' >&7; sleep 0.3
echo 'pad 1 west 1' >&7; echo 'midi 2 b0 07 40' >&7; sleep 0.3
X"
```

In tests `ed.devices.said` takes the same as `News`, see ui/devices/tests.rs. Real devices are never listened to there.

## Freesound without a key

`tools/freesound.py` stands in for it, with sounds and answers that are made up. Only a debug build asks another address:

```
tools/remote.sh "python3 tools/freesound.py 8033 & RUSTCUT_FREESOUND=http://127.0.0.1:8033 XDG_CACHE_HOME=/tmp/rustcut-<yours>-cache tools/shot.sh name project <<'X' ... X
kill %1"
```

Any word is a key there, `wrong`, `limit` and `down` are the ones that fail, and nobody has a sound for `nothing`. The cache of your own keeps the made up sounds out of everybody else's.

## Measuring speed curves and made-up frames

```
tools/remote.sh "RUSTCUT_FOOTAGE=~/some-video.mp4 cargo test play_ramps -- --ignored --nocapture"       # what comes too late
tools/remote.sh "RUSTCUT_FOOTAGE=~/film.mp4 CUTS='1.2 3.4' cargo test scenes_in_footage -- --ignored --nocapture"  # how quick, what is missed and wrong
tools/remote.sh "RUSTCUT_FOOTAGE=~/people.mp4 AT=0.4,2 cargo test flow_on_footage -- --ignored --nocapture"  # how far off, pictures in shots/
```

For a morph cut, with six moments of it in shots/, a dissolve to compare and a map of what was trusted:

```
tools/remote.sh "FOOTAGE=~/interview.mp4 AT='4.5,0.7 7,2' cargo test morph_on_footage -- --ignored --nocapture"  # cut at 4.5 s, 0.7 s left out
```

## Finding people

Tests take bright things for people and need no download. With the real network (`path` of `fetch::PEOPLE`, or the file anywhere):

```
tools/remote.sh "RUSTCUT_PEOPLE=~/rvm_mobilenetv3_fp16.onnx RUSTCUT_FOOTAGE=~/people.mp4 FROM=1 TO=3 cargo test --release look_for_people -- --ignored --nocapture"  # how quick, how large. SLOW=1 as without AVX2
```

A build for development looks ten times slower than a release. The window takes the file from another address with `RUSTCUT_MODELS=file:///folder/`.

## Finding things

Tests take bright things for the one that was clicked on and need no download. The real network is compared with that of its authors by `tools/things.py`, which says how. In the window it can come from a folder: `XDG_DATA_HOME=/tmp/rustcut-<yours>-data RUSTCUT_MODELS=file:///folder/`. A build for development is far too slow for it, `CARGO_PROFILE_DEV_OPT_LEVEL=2` makes it usable.

## Finding footage by words

Tests know red, green and blue and need no download. A small made-up network is compared with torch in every run (`the_sums_are_those_of_torch`), the real one by hand: `tools/find.py` says how its file is made and compared, `same_as_its_authors` prints the order of the pictures for every question. What it finds in a film, how quick, with pictures in shots/:

```
tools/remote.sh "RUSTCUT_FIND=~/siglip2-b32-256-int8.safetensors RUSTCUT_FOOTAGE=~/film.mp4 ASK='car at night;@12.5' cargo test --release --lib look_through_footage -- --ignored --nocapture"
```

`@12.5` asks for what is like that second. In the window it can come from a folder, as the one for things.

## Comparing Lottie files

`tools/remote.sh "LOTTIE=/tmp/folder AT=0.1,0.5 cargo test lottie_sheet -- --ignored --nocapture"` draws every file of a folder at these parts of its length into `shots/lottie`, as raw rgba 512 pixels high, and says how long it took and what is missing. The python packages `thorvg-python` and `rlottie-python` draw the same for a comparison, `Tests/Samples` of github.com/airbnb/lottie-ios (Apache-2.0) has many files. `MANY=20000 cargo test random_damage` breaks more files than usual.

## Measuring speed

- `tools/remote.sh "FOOTAGE=~/rustcut/media cargo test work_per_picture -- --ignored --nocapture"` counts passes, pixels, bytes to the card and processor time for a picture with every effect and transition, `ONLY=Cartoon` for some. The counts are the same on every computer, the times are those of a software renderer.
- `tools/remote.sh "CARGO_PROFILE_DEV_OPT_LEVEL=2 tools/weak.sh project.rustcut"` plays and scrubs a project in the window as on a computer with four threads, 8 GB and no graphics card. For each part it says how much memory and processor rustcut and its ffmpeg take, and which threads. Look at the processor time for each round of the window: how many there are depends on who else works on that machine.
- `RUSTCUT_PACE=file` in a debug build writes a line each time the window is drawn: when, how many ms, with a new picture or not, and who asked for it. A window that rests but is drawn again and again shows up there with its reason.

## Before you commit

```
tools/check.sh && git commit ...
```

Formatting and every test, and it stops when one fails. A failing test that "has nothing to do with it" still has a reason: find it.
