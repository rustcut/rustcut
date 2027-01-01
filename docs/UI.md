# How rustcut should feel

rustcut unites the best of every big editor. It opens as easy as CapCut, and everything the professional programs are loved for is one click away, not missing. Two people have to feel at home: someone who has only used CapCut finds everything in the first minute, and someone from Premiere, Resolve, Vegas, After Effects or Final Cut finds the way of working they are used to.

So: simple is the start, never the limit. If a rule below seems to ask for less power, fold the power away, do not leave it out.

## What we take from whom

| From | What |
|---|---|
| CapCut | Tabs with things to add on the left, details on the right that fit the clip, the magnetic main track, one short toolbar, its keys, everything saved by itself |
| Premiere | Panels that dock anywhere, saved layouts, source viewer next to the player with in and out points, insert and overwrite, Q/W trims, J/K/L, every action on a key, exact numbers everywhere |
| After Effects | Every value has keyframes, rows of keyframes under each other, the graph editor, motion paths in the player, dragging a number sideways to change it, expressions later |
| DaVinci Resolve | Pages for kinds of work, a small overview of the whole timeline above the detailed one, colour wheels and scopes, the audio mixer, node view later |
| Vegas | Working right on the clip: overlap two clips for a crossfade, drag the corners to fade, drag the volume or opacity line, Ctrl+drag an edge to stretch time, the wheel zooms |
| Final Cut | Clips make room for each other, attached clips move along, moving the mouse over a clip previews it |
| Audition, Fairlight | Meters you can trust, faders with dB scales, solo and mute, track effects |

What we avoid, from complaints about Kdenlive and Shotcut: rows of tiny icons, an export window full of codec terms, effects that are hard to find, having to create tracks by hand, zoom that jumps away from the playhead, a first-start wizard.

A new person gets a tutorial all the same (`ui/tutorial.rs`), but no windows of text: it happens in the real program, on the real buttons and on an example. The rest is dimmed, a bubble says in a sentence or two what to do, and the step is over when it was **done**, however. Nothing is locked, every step can be skipped, Escape leaves. Only what there is to see, like the panels at the start, has a "Keep going". It is there once, and in the menu Help. The first course tells a story in six named parts and goes on where somebody stopped, so it may be long, a step may not. It names no colour, key or place that people can change, and what it switches or moves for itself is put back at the end.

## Pages and panels

The top bar has pages, like Resolve: **Cut** (the CapCut-like start), **Assemble** (source viewer, long footage), **Animate** (keyframes and curves), **Sound** (mixer), **Colour** (scopes). Effects follows with its features. A page is only a layout of panels, the project and the playhead stay the same. A page that only adds a panel starts from how Cut looks, so player and library stay where they are. People can rename, copy, move and remove pages (right click) and add their own (+).

Every panel can be shown, hidden, resized, stacked as tabs and dragged elsewhere (View, Arrange panels), on every page, and the layout is remembered. Each can have a window of its own (View, In a window of its own, or the sign in its header while arranging), which is there on every page and goes back to its place when it is closed. Fullscreen makes the window of the player large, not the main one. `src/ui/workspace.rs` holds this. A panel must therefore work in any size from about 240 x 160 up, wide or tall, and never assume where it is.

## The Cut page

```
+--------------------------------------------------------------+
| File Edit View | Cut Assemble Animate Sound   name    Export |
+-----------------+----------------------------+---------------+
| Media Text      |                            | Video Sound   |
| Sound ...       |          player            | Speed         |
|                 |                            | Animation     |
|  things to add  |  0:03 / 0:24   >   ratio   | (this clip)   |
+-----------------+----------------------------+---------------+
| split  <|  |>  delete ...            magnet snap link  -o-+  |
| overview of the whole video                                   |
| timeline, full width                                          |
+--------------------------------------------------------------+
```

- **Turned on a device:** while a knob or fader of a MIDI controller turns something, a small bar at the lower edge says what and how much. A yellow mark is the fader, when it has not reached the value yet. The value of the details a knob belongs to has an orange line at its left.
- **Words** are translated ([RECIPES.md](RECIPES.md#a-text-on-the-screen)), and other languages need more room: a third more letters is normal. Give a word the room it needs instead of a fixed width, and look at new things in Russian too. A name under a card has to fit without dots, a test looks at that.
- **Drawn in the player:** the pencil on a shape takes it into the hand, the next drag in the player draws it. What to do stands at the lower edge of the player, Escape stops. Arrows are pulled at their ends and bent in the middle, a double click on a path shows its points.
- **Left: things you can add.** Tabs with an icon and a word, in a narrow panel only the words, in two rows. Every card is added the same way: drag it to the timeline, or click it (`Card::plus`, `adds` for one without a +). Who switches off "One click adds from the library" in the settings selects with a click and adds with a double click or the +. Files in Media are always selected by a click. Moving the mouse over an item previews it.
- **Edits** are cards that move: zoom, shake, flash and speed in one click, on the selected clips or the one at the playhead. Strength and "On every" beat stand above them, and in the details with the way to take the edit off. Beside them are the ready-made animations, the same as in the details, because nobody looks for them there first.
- **From others** stands at the lower edge of every tab that has something people share, when the panel is high enough, and changes the cards above into theirs, each with its author and licence. An arrow down takes one, then it stands among one's own. Stickers and sounds have a plus like all cards, which takes and adds them at once. The window with the templates has the same as a button.
- **Right: the selected clip.** Tabs, not one long list. The first tab shows the few values used daily, the rest sits folded under "More". With nothing selected: project size, frame rate, length.
- **Search everything** (Ctrl+P, `ui/search.rs`) finds commands, all cards, files, clips, markers, settings and every sentence somebody said in a file. Enter does what the key, the card or a click would do. What can be added or set has to be found there too.
- **Player:** time on the left, play in the middle, shape of the video and fullscreen on the right. Nothing else unless asked for.
- **Timeline:** the main track is taller and in the middle, picture and text above it, sound below it.

## The Details panel

Show the thing and let people grab it, numbers come second. No long list of sliders.

- On top: small picture, name, kind and length, then copy, paste and reset of everything.
- **Groups** (`row::group`): a heading, space above it, "Reset" at its right once something in it was changed. A double click on a heading or on the name of a value resets it too.
- **Video:** the canvas in small. The clip on it is moved and scaled with the same code as in the player (`preview::handles`, a `View` with `pick: false`). Tiles draw what they do. Crop is made in the player (`ed.cropping`), the panel only has the switch and the shapes. The frame in the player has a dot at each corner for the size and one at each side that stretches in that direction, twice on it is the way back. At the sides of a text the lines get longer, letters are stretched in the panel. The lock beside the size opens when a side is pulled and shows width and height.
- **Sound, fades:** `strip.rs` draws the clip, its corners are the fades, its line is the volume.
- **Speed:** chips, slider, and a length that can be typed: the speed follows.
- **A right click on a value** says what else can move it: music, beat, another value, a formula. Its settings open right below the value (`inspector/drive.rs`).
- **3D:** a switch, and below it a sheet one turns by dragging it. In the player there are arrows for the three ways and rings to turn. While a camera is selected the whole player moves it: drag to go around, right button to the side, wheel to go closer.
- **Displacement** has its ready ones on top (heat, water, smoke, glass, a liquid beat, fabric), the same as the cards beside it in the library, and below them "Bent by": a pattern, another track with the name of the clip that lies there, or a file. What bends a clip is not seen itself until "Show it too" is on.
- **A text:** its styles stand below its words, for flat letters or for those in 3D, whichever it is. The switch between the two is the one of "3D" under Position. Below are only values one can see on it: gold has no outline. Words selected in the field or in the player get font, size and colour for themselves, a line above the rows says so, and what belongs to all of the text is grey meanwhile. With nothing selected everything is for the whole text, also for words that had something of their own, only a larger word stays so many times as large. A ready style leaves those words alone.
- **Writing on a text** shows it whole and in its place, with all that is grouped with it, wherever its animations are at the playhead. A text that is set to the left gets longer to the right, and another line pushes what stands above and below in the same group.
- **The export window** asks where the video goes and not what it is: YouTube, a phone, a chat, or as good as possible. Each line says what it makes and how large that gets, and Export is the second click. Everything else is under "All settings", and only then the other goals make room. Who changes something there sees "changed" at the goal and a Reset. A line of one's own is made by saving the settings. The picture is always what the file will have, also its shape, and what gets lost at the sides is dark. It stays in its place while the export runs and when it is done.
- **Timeline for another editor** (File, the search, under "Other files" in the settings of an export) asks for the program, never for a format, and lists what does not go along with the names of the clips before anything is saved.
- **Credits** go over the whole length of their clip, by whole pixels in every frame, so they never shake. A list that is pasted into them is set by itself, and the clip gets long enough to be read. Its Animation tab says how fast that is, and ends the clip with the last line.
- **Recording the screen on Wayland** has no list of screens, the desktop asks in a window of its own. The place of the picture and a button open that, and beside it stands what was chosen. Nothing opens it by itself. What a system does not tell, keys on a Mac, clicks and keys on Wayland, is grey with a line that says why.
- **Tracking** is a tab of a video: mark a thing in the player, and it is there as a line with a bar that shows how sure it was. The box in the player can be pulled where it is wrong, and it goes on from there. What can go along says so in a row "Follows", which masks, effects and clips have.
- **Remove the background** is a command, in the menu of a clip too, and puts the effect "No background" on it. Its first line fetches what finds people, or says how far that is, with Stop. What is ready shows in the player at once, from the playhead on. A right click on a title puts it behind the people of the video below: that video lies over the title once more, without its background.
- **Object** is a mask like Box or Pen: a click in the player covers the thing under it with a colour, another one adds, Alt+click takes away, a click on a sign removes it. While one clicks the clip is whole, Enter or playing shows the result. The panel fetches what it takes and says how far following is. On an effect only the line is drawn, so one sees what the effect does.
- **Baking:** "Bake for smooth playback" in the menu of a clip makes a finished picture of the chosen clips. A flash on the clip is empty while that is made and full when it plays from it. In the same place then stands "Unpack the baked clip".
- **Several cameras:** "Multicam" in Tools, in the menu of a clip under "Group and compound clip" and in that of files chosen with Ctrl in the library asks which files belong together, puts them in step, and says who could not be. Over such a clip the player shows all cameras with their numbers, a click or 1 to 9 chooses: a cut while it plays, the piece at the playhead when it stands still. The button in the bar of the player goes back to the finished picture. On the timeline a piece has the number, the name and the pictures of its camera. Its tab Cameras has the same and the microphone that is heard.
- **Find highlights:** the liveliest moments of a long recording as a ranked list, each with a tick, a picture that plays it and a word about why. Above it lies the whole recording, below the player the ends to pull. The number and the length can be changed at once, listening is done only once. It says itself that it goes by loudness and movement and understands nothing.
- **Describe what you look for:** the binoculars beside the search of the library put a field and the moments in the place of the files. The best comes first under "The closest there is", and never a number or a percent, as nobody can tell what is not there from what is. A moment plays under the mouse, a click opens it in Source with its part marked, and it can be dragged to the timeline. Before the first time it says what it does, how long that takes and that nothing leaves the computer. In the search the moments stand behind all that has such a name.
- **Make a rough cut** is offered in the empty player as soon as there is footage, for who does not know how to begin. It asks for files, a song, a mood in plain words, a length and a shape, says that it measures and understands nothing, and puts its cut on a timeline of its own. "Another one" makes another, a row of numbers goes from one to the next, and what was left out is listed with the way to use it all the same.
- **Add a sound** stands below a transition, an edit and an animation that comes in, and in the menu of a clip. At most six sounds for that moment, one's own first: play hears them with the picture, a click puts one there. Without a fitting one it opens the search at Freesound with a word typed in.
- **Transcript:** what is said as text, a panel like the others, on Assemble in front of Source until a file is opened there. A click goes to a word, Delete cuts, what was cut out stays crossed out in its place and a click brings it back. What somebody else says at the same time is crossed out in red before it goes. Selected words are dragged to another place, or Ctrl+X and Ctrl+V, and the video moves along. "Clean up" marks everything in the text first: with a yellow line through it goes, without one it stays, a click changes that. "Beep" hides a word, which shows with stars like in the captions, and "Find swear words" chooses them in the same view. "Hide the jumps" stands below the text once there are cuts, and in "Clean up": from then on the picture flows on at every cut between words.
- **A voice of the computer:** its words stand on top of its Sound tab and can be corrected there. When the text it reads was changed, it says so in yellow, and "Say it again" replaces the sound in its place.
- **A caption:** below its words stands "Same look for all captions", and it is on.
- One switch for on and off (`widgets::toggle`), never a pair of buttons.
- The diamond of a value shows under the mouse, or always once the value has keys. In a narrow panel the way to the next key is in its right click menu.
- Everything works from 240 wide and for several clips, "mixed" stands where they differ.

## Without a mouse

Everything in the window is reached with the keyboard too, `ui/reach.rs` does that for all panels.

- **Nobody who uses the mouse notices.** Only Tab, Shift+Tab or F6 begin it, a click ends it. Until then Space, the arrows and the letters are for the timeline, as always. Space plays everywhere, only in windows and menus it presses a button.
- **Tab** goes to the next thing, in the order one reads. What belongs together is one stop: a row of tabs, a grid of cards, the toolbar, the heads of the tracks, the clips. **Arrows** move inside, a list scrolls along, and at its edge they go on to what lies beside it in the panel.
- **F6** goes to the next part: the bar, each panel, the window on top. One arrives where one was the last time.
- **Enter** is the click. On a card it adds, on a file too, on a clip it brings the playhead. **Shift+F10** or the menu key is the right button.
- **Escape** goes back: out of a menu to its button, out of a window to what was used before, and then out of the keyboard altogether. Only the next one deselects.
- **On the timeline** arrows go from clip to clip and to the track above and below, and select. Shift+Enter keeps several. Ctrl+Left and Right move them, Shift+Alt the end, Ctrl+Shift the start, Ctrl+Shift+Up and Down go to another track. Under the magnet they change places. Many strokes are one undo.
- **What is pulled** takes arrows while it has the keyboard, ten steps with Shift: faders, dials, wheels, fades, grips, the clip in the player.
- The line around what has the keyboard is always the accent with an edge, drawn in one place. Signs without a word show their name beside it.

## Look

All of it is in `src/ui/theme.rs` and `src/ui/widgets/`. Panels put the shared parts together and choose no colour, corner or text size themselves, a test in `theme.rs` looks for that.

- **Four themes,** dark, darker, light and high contrast. Panels only know the dark colours, `theme/look.rs` recolours what they have painted. What shows colours of the video has to say so: `theme::keep` for a field with a colour somebody chose, `theme::dark` for a place that is light on dark in every theme (scopes, tones), `theme::STAGE` as the ground of cards with white letters, `theme::shown` for the corners of a `Mesh`. Pure black and white stay as they are. Try new things with `LOOK=Light tools/shot.sh`.
- **High contrast** has black ground, 7 to 1 for every text, and a line around what looks like a button or a field by its ground and size. `every_text_can_be_read_in_every_look` measures all texts in the window, also with a new panel once it is in `Panel::ALL`.
- **No meaning by colour alone.** Good and bad, the three colours of a scope and the directions in space also differ by place, form, a letter or a word. `theme::apart` is on for people who take red for green: `GOOD` is blue then, the axes are others, the histogram has rows.
- **Less movement** (`settings.is_calm()`) is for the window: nothing slides, blinks or falls. What moves by itself and is new has to ask it.
- **Density** (compact, usual, roomy) is the zoom of the window with letters that are scaled the other way, so no panel has to know it. `DENSITY=Compact tools/shot.sh` shows where a text needs more room, `theme::wider()` says how much.
- **Snow** (`snow.rs`) falls from 20 December to 14 January, the only decoration there is. Never over the video or a window, not while something plays or is exported, and it can be switched off. `SNOW=true tools/shot.sh` shows it.
- **Greys** have R = G = B, because a tint around a picture changes how its colours are seen. From dark to light: `BACK` (around pictures, under clips, in fields), `PANEL`, `RAISED` (can be clicked), `LINE`, `HOVER`, `ON` (pressed or switched on). `TEXT` has at least 7:1 on all of them, `DIM` 4.5:1 up to `HOVER`. A test counts it.
- **Colour** is for the video, clips, keyframes, meters and warnings.
- **Accent:** orange, for the playhead, what is selected, and Export, the only filled button. Tabs, pages and switches are neutral. Over pictures it gets a dark edge (`theme::edge`), or it would be lost on skin.
- **Type:** Fira Sans in two weights and four sizes: `SMALL` 11, `BODY` 13, `TITLE` 15, `BIG` 24. All figures are equally wide, so numbers need no other font. `tools/fonts.sh` makes the files in `assets/`.
- **Icons:** Phosphor, normal for off and filled for on. Name a new one in `widgets/icons.rs`, only those get into the program.
- **Shape:** one corner, `ROUND` 3. Panels are square, with a gap of 3 between them and no lines. Heights: `ROW` 24 in panels, `BAR` 28 in toolbars and windows. Groups are set apart by space.
- **Shared parts:** `icon_button`, `icon_at`, `toggle`, `choice`, `tabs`, `slider`, `dropdown`, `fold`, `item` (menu line with its key), `tip`, `big` and `main` (buttons of windows), `export`, `window`, `modal`, `empty`, `drop_frame`, `readout`, `chip`, `Card`, `ring`. Plain egui buttons, number and text fields get their look from the theme.
- **Escape** closes the window on top. A menu, a list or a text field that is open takes the first one. `window` and `modal` do that by themselves.
- **Clips:** the name stands on a strip of its own with a sign for the kind, orange with dark letters when selected. Nothing is drawn over the name.
- **Only here:** the playhead carries its time, and the overview shows the film in its own colours, so a scene is found by how it looks.

## Rules

1. **No dead ends.** An empty panel says what to do in one sentence, and is itself the place to do it: click or drop.
2. **The common way is the default.** Magnet, snapping and link are on. The first video sets the size and frame rate. New tracks appear when something is dropped where none is.
3. **Show the common, fold the rest.** What few people touch in a normal edit goes under "More", the right click menu, another page or the settings. Never leave it out: a professional must be able to reach it, bind it to a key and pin it open.
4. **Both direct and exact.** Move, scale, rotate, crop, trim, fade and change volume by dragging the thing itself. Every number can also be typed, or dragged sideways (Shift = finer, Ctrl = coarser).
5. **Every change shows at once** in the player, and one undo takes it back. No "Apply" buttons, no questions, except before losing work.
6. **Plain words.** "Smaller file" and "Better quality" before "CRF". The technical term may follow in the tooltip.
7. **Targets are big enough:** toolbar buttons at least 28 px high, trim edges react 8 px wide, icons come with a tooltip that names the action and its key.
8. **Quiet look.** Flat dark greys without a tint, one accent colour for playhead, selection and Export. The video is the most colourful thing on screen. No gradients, no shadows, no decoration.
9. **The mouse says what will happen.** Different cursors for move, trim, roll, fade and cut.
10. **Same thing, same place.** A tab, button or menu entry never moves because something else is selected.
