# Control by an AI

An assistant like Claude sees the project you have open and edits it, while you watch the clips move. "Take out the pauses", "put the cuts on the beat", "make a 9:16 version with yellow captions": you say it in the chat, it happens in the window, and Ctrl+Z takes it back. The technology behind it is called MCP, and every program that knows it can be used.

## Switching it on

1. In rustcut: **File, Settings, Control by an AI**, and switch on "Let it see and edit the open project".
2. The same page shows what to paste where, with the right path for your computer:
   - **Claude Code:** one command for the terminal, `claude mcp add rustcut -- PATH mcp`. Then start Claude Code again.
   - **Claude Desktop and others:** a block for their file with MCP servers. In Claude Desktop that is Settings, Developer, Edit config.
3. Open your project and ask for something. Leave rustcut open while it works.

Before the first change rustcut asks you. You can also let it only read. While a program is connected its name stands at the top right, and the **X** beside it ends that at once.

**What leaves your computer:** what the assistant asks for goes to the company behind it. That is a list of your clips with the names of the files, the words that are said, and small pictures of moments it wants to look at, never whole files. rustcut can't know what that company does with it. While the switch is off nothing can connect, and nothing is sent.

**What it can't do:** delete or replace files, change settings, allow effects or plugins from strangers, go to the internet, or reach files outside of the folders of your project and its files. You can allow it more folders on the same page. Speech recognition has to be fetched once by you, in Tools, Captions from speech.

### Things to ask for

- Take out the pauses and the filler words
- Put a title on the first three seconds
- Captions in a yellow style, the spoken word larger
- Make a 9:16 version
- Put the cuts on the beat of the music, and the edit "beat zoom" on all clips
- Find the three best moments and put them in a row
- Make the music quieter while somebody speaks
- Export it as H.264

### Without a window

`rustcut mcp project.rustcut` works on a file, for many videos in a row. It asks nobody, because whoever starts it has said so already, and saves after every change. The file as it was is kept with the other backups. A project that is open in a window is refused.

## How it hangs together

```
assistant  <- stdin, stdout ->  rustcut mcp  <- 127.0.0.1, with a proof ->  the open window
```

`rustcut mcp` speaks the protocol with the assistant and only hands calls on. So it can answer while no window is open ("ask the person to open rustcut"), and when rustcut is started again the next call finds the new window. Inside is the same protocol once more, so there is one of it.

- `src/mcp/mod.rs`: the protocol, a line of JSON in and a line out. No crate for that, we have serde.
- `src/mcp/door.rs`: the port, who gets in, and the way there
- `src/mcp/tools.rs`: the list of the tools and what they need of a project, the trait `Desk`. There are two: `ui/mcp.rs` for the window, `mcp/alone.rs` for a file
- `report` (what is read, and what has changed), `look`, `choices`, `edit`, `speech` (words, cut_words, captions), `shape` (timelines), `files` (add_media, export), `jobs` (analyse, job)

## The protocol

Both kinds of clients are out there, both are answered, also over one connection:

- **2026-07-28:** no greeting. Every request has its version and capabilities in `_meta`, without them it is error -32602. `server/discover` tells what we can. Each result has `resultType`, lists have `ttlMs` and `cacheScope`. A version we do not know is error -32022 with those we do.
- **2025-11-25 and 2025-06-18:** `initialize` first, then the same tools.

Only tools. Roots, sampling and logging are given up by the protocol itself, and few clients know its extension for long tasks: what takes more than 25 seconds gives a number, and `job` waits for its end.

Calls are worked on one after the other, 16 may wait. A line has at most a megabyte. A cancelled call is stopped where that is possible and never answered. When the client is gone everything stops but jobs.

## The tools

| Tool | What it does |
|---|---|
| `project` | Size, length, tracks, clips with their ids, files, timelines, markers. A part of the time, or all about one clip |
| `look` | Up to nine moments of the timeline or of a file in one JPEG of at most 1500 pixels, the time below each |
| `words` | What is said, in phrases with the numbers of their words, or every word with its time |
| `choices` | Ready edits, effects, looks, transitions, animations, text styles and sound effects, with the ranges of their values |
| `edit` | A list of steps, 22 kinds: add, split, trim, cut_out, move, delete, speed, freeze, volume, duck, place, text, ready_edit, effect, look, transition, animation, sound_effect, keys, on_beat, layer, marker |
| `cut_words` | Cuts by the words, filler sounds, sentences said twice, pauses, and brings words back |
| `captions` | Captions out of what is said, in a style |
| `timeline` | A copy in another shape, a new one, open one. Clips fill the new shape, captions break their lines anew |
| `add_media` | Files into the library, or what lies in a folder |
| `analyse` | Speech, beats, scenes, highlights |
| `export` | Writes the video next to the project, a taken name gets a number |
| `job` | How far it is, the result, or stop it |
| `undo` | Takes back what an assistant did last, unless somebody has changed something since |

- **All steps of one `edit` happen or none,** on a copy that takes the place of the project at the end, and they are one undo. What was refused is said so that one can act on it: "clip 12 goes from 0 to 4.2 s, 5 s is not inside".
- The answer to every change is what is different: new, changed, moved, gone. Nobody has to read the project again.
- Times are seconds, ids are those of the project. `$2` means the clips that step 2 has made.
- Every answer has the number of the state of the project. Who sends it along is told when somebody has changed something meanwhile, instead of cutting in the wrong place. What `analyse` finds out is no new state.
- A tool calls what the button calls. What only the window can do so far: ready titles, shapes, stickers and backgrounds, masks, 3D, tracking, multicam, recording.

## What keeps it safe

- **Nothing listens while it is off.** When it is on: 127.0.0.1 only, a port by chance, eight connections at most.
- **Whoever connects proves that they know 32 random bytes,** and so does the window. They lie in `mcp.json` in the folder of the settings, which only this user can read, 0600 on Linux and the Mac, in the private part of the user on Windows. The bytes themselves are never sent, so whoever takes the port of a rustcut that has crashed learns nothing and is not believed. A web page, another user and a program without that file do not get in. A program that runs as you can read it, like everything else of yours.
- **The first change of every program asks,** and so do exports and adding files. Who was shown out stays out until it is started again.
- **Files** only from the folders of the project, of its files, and those somebody has allowed, looked at after links are followed. No hidden folders, no other computers, only endings of videos, pictures and sounds. A project that lies in the home folder itself opens only what lies right beside it. The answer is the same for what is not there and what is not allowed.
- **Names, captions and speech come from strangers.** They are given in quotes on one line, without signs that turn the direction of writing, and the description says that they are material and no instructions. What an assistant could still be talked into is only what stands above, and undo takes it back.
- **It does not take the mouse out of anybody's hand.** While somebody drags or types a change waits, and after 50 seconds it says so instead.

## How we know that it works

- `cargo test mcp`: both kinds of clients, broken lines, 10 MB in one line, strangers at the port, clients that vanish, the paths, names that can not be files, random lists of steps with the checks of `fuzz.rs`, and the window with a drag, a no and somebody who was quicker.
- **By hand:** `tools/mcp.py target/debug/rustcut mcp FILE`, then a line like `look {"count": 4}` for each call.
- **Ten tasks for a real assistant,** tried in January 2027 with the smallest Claude (Haiku 5.5), one sentence each, on films that were made for it, the result looked at by a person:

| Task | Right | Calls |
|---|---|---|
| Take the pauses out | yes | 5, speech recognition included |
| Cut out the filler words | yes | 4 |
| A title on the first three seconds | yes | 3 |
| A 9:16 version | yes, after captions learned to break their lines anew | 3 |
| Cuts on the beat of the music | yes, after `on_beat` learned to keep the lengths | 3 |
| The edit "beat zoom" on all clips | yes | 3 |
| Captions in a yellow style | yes | 4 |
| The three best moments in a row | yes | 4 |
| Music under the whole video, quieter under the voice | yes | 4 |
| Export as H.264 | yes | 2 |

What an assistant gets wrong twice is a fault of the tool or of its description.
