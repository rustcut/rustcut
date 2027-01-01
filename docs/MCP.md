# Programs that edit for you: the MCP server

A plan, nothing of it is built yet. An assistant like Claude gets to see the open project and to edit it, while somebody watches the clips move in the window. In the settings it is called "Control by an AI", with "MCP" small beside it.

## How it hangs together

```
assistant  <- stdin, stdout ->  rustcut mcp  <- 127.0.0.1, with a secret ->  the open window
```

- `rustcut mcp` only hands lines on. The server is in the window, because that is where the project, undo and the renderer are.
- `rustcut mcp project.rustcut` works without a window, on that file. The same tools, for many videos in a row.
- The window listens only while the switch is on. It writes its port and 32 random bytes into a file in the folder of the settings that only this user may read, and whoever connects has to say them first. So no web page and no other user gets in, and it needs nothing but the standard library on all three systems.
- No crate for the protocol: a line of JSON in, a line of JSON out, and we have serde.

## The protocol

Both kinds of clients are out there, so we speak both:

- **2026-07-28:** no greeting. Every request has its version in `_meta`, `server/discover` tells what we can. Each result has `resultType`, lists have `ttlMs` and `cacheScope`. A version we do not know is error -32022 with those we do.
- **2025-11-25 and 2025-06-18:** `initialize` first, then the same tools.

Only tools. Roots, sampling and logging are given up by the protocol itself. Long work does not use the extension for tasks, few clients know it: a tool gives a number, `job` asks how far it is.

## Tools

Few and strong ones. An assistant gets worse with every tool it has to choose from, and a hundred small calls are a hundred chances to go wrong.

| Tool | What it does |
|---|---|
| `project` | Size, frame rate, length, tracks, clips with their ids, media, markers. A part of the time when asked, or it is too much at once |
| `look` | Pictures of up to nine moments of the timeline or of a file, in one image |
| `words` | What is said, each word with its id and time |
| `choices` | The effects, edits, transitions, animations, looks, titles and sounds there are, found by words, with the names and limits of their values |
| `edit` | A list of steps: split, trim, move, delete, speed, volume, place, text, effect, edit, transition, animation, keyframe, marker, media onto the timeline |
| `cut_words` | Cuts by the text, takes out filler words and pauses, brings words back |
| `captions` | Makes captions out of what is said, in a style |
| `analyse` | Starts speech recognition, beats, scenes or highlights. Gives a job |
| `add_media` | Files into the library, only from folders that are allowed |
| `timeline` | A new timeline, another size such as 9:16, open one |
| `export` | Starts an export. Gives a job |
| `job` | How far it is, the result, or stop it |
| `undo` | Takes back what the assistant did last |

- **All steps of one `edit` happen or none,** and they are one undo. The answer says what changed: new ids, new times, and what was refused and why in a sentence one can act on ("clip 12 ends at 4.2 s, it can't be split at 5 s").
- Times are seconds. Ids are those of the project, they stay the same.
- Every answer has the number of the state of the project. Who sends it along with an edit is told when somebody has changed something meanwhile, instead of cutting in the wrong place.
- A tool calls what the button calls. No second way to do anything.

## What keeps it safe

- **Off until somebody switches it on.** Then a sign in the bar of the window says that an assistant is connected, with one click to end it. The first change of every connection asks.
- **It reaches no more than it has to.** Files: the folders of the project, of its media, and those one has allowed, looked at after links are followed. Nothing is deleted, nothing is replaced, exports get a new name. No settings, no plugins, no shell, no network.
- **It does not take the mouse out of anybody's hand.** While somebody drags or types, an edit waits.
- **Names, captions and speech come from strangers.** They are handed over as data, and the description of the tools says so. What an assistant could be talked into by them is still only what stands above, and undo takes it back.
- **It is said plainly:** what the assistant asks for, words and pictures, goes to the company behind it. This is the only way anything of a project leaves the computer, so INSTALL.md, the website ("What it contacts") and the switch itself say so.

## How we know that it works

- Tests without a window for the protocol, both kinds, broken lines, 10 MB in one line, two clients, a wrong secret.
- Every step of `edit` against the same thing done by hand, and random lists of steps with the checks of `fuzz.rs`.
- Ten tasks for a real assistant on a prepared project ("take out the pauses, put the cuts on the beat, make a 9:16 version"), looked at by a person. What it gets wrong twice is a fault of the tool or of its description.
