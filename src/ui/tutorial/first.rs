//! The first course: a film with a dull middle, a wrong marker, and music that is too long. Nothing in here but what is said and asked for,
//! `course.rs` explains the words. No text names a colour of the window, a key or a place that somebody can have changed.
use super::course::{HEART, Is::*, LINE, Line, Make, Moment::*, Part, STEP, Spot, Thing::*, To, Told, View, What};
use crate::model::{MotionKind, When};
use crate::ui::Action;
use crate::ui::workspace::Panel;

const LIBRARY: &[Panel] = &[Panel::Library, Panel::Timeline];
const CUTTING: &[Panel] = &[Panel::Timeline, Panel::Player];
const DETAILS: &[Panel] = &[Panel::Details, Panel::Player];
const PLAYER: &[Panel] = &[Panel::Player];

/// the film is not lost, and was cut at both ends of the grey part
const WHOLE: &[super::course::Is] = &[Has(Day), Has(Night)];
const IN_THREE: &[super::course::Is] = &[Has(Day), Has(Snail), Has(Night), Cut(Cut1), Cut(Cut2)];

pub const PARTS: &[Part] = &[
    Part {
        name: "The window",
        steps: &[
            Told {
                key: "library",
                view: &[View::Tab("Media")],
                lines: &[Line {
                    text: "On the left is everything you make a video from: your files, text, music, effects.",
                    at: Spot::Named("Library"),
                    see: &[Panel::Library],
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "player",
                lines: &[Line {
                    text: "In the middle is the player. That's where you see what you're making.",
                    at: Spot::Named("Player"),
                    see: PLAYER,
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "details",
                lines: &[Line {
                    text: "On the right are the details. Click anything, and you can change it here.",
                    at: Spot::Named("Details"),
                    see: &[Panel::Details],
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "timeline",
                lines: &[Line {
                    text: "Down here is the timeline. This is where your video comes together, from left to right.",
                    at: Spot::Named("Timeline"),
                    see: &[Panel::Timeline],
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "pages",
                lines: &[Line {
                    text: "At the top are pages. Same project, different tools at hand, for sound or colour for example.",
                    at: Spot::Named("pages"),
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "export",
                lines: &[Line { text: "And Export turns it all into a finished video.", at: Spot::Named("export"), ..LINE }],
                ..STEP
            },
            Told {
                key: "edge",
                lines: &[Line {
                    text: "You can arrange all of this however you like. Watch: grab the edge between two panels and pull.",
                    at: Spot::Named("edge"),
                    see: &[Panel::Library, Panel::Player],
                    until: Watched,
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "resize",
                lines: &[Line {
                    text: "Your turn: pull this edge. To put everything back, use View > Reset this page.",
                    at: Spot::Named("edge"),
                    see: &[Panel::Library, Panel::Player],
                    until: Resized,
                    ..LINE
                }],
                ..STEP
            },
        ],
    },
    Part {
        name: "The first cut",
        steps: &[
            Told {
                key: "film",
                view: &[View::Tab("Media")],
                lines: &[
                    Line {
                        text: "Open Media, that's where your files are.",
                        at: Spot::Tab("Media"),
                        see: LIBRARY,
                        until: Any(&[Tab("Media"), Has(Film)]),
                        ..LINE
                    },
                    Line {
                        text: "Right, let's get to work. Here's a clip, drag it down onto the timeline. You can drop your own files there too, straight from a folder.",
                        at: Spot::File(Film),
                        to: To::Time(Start),
                        see: LIBRARY,
                        until: Has(Film),
                        ..LINE
                    },
                ],
                skip: &[Make::Put(Film)],
                ..STEP
            },
            Told {
                key: "play",
                view: &[View::Seek(Start, 0), View::Fit],
                needs: WHOLE,
                lines: &[Line {
                    text: "Let's see what we've got. Press play.",
                    at: Spot::Button(Action::Play),
                    see: PLAYER,
                    until: Played,
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "dull",
                view: &[View::Seek(Cut1, 90)],
                needs: WHOLE,
                lines: &[Line {
                    text: "Hm, a bit dull. Nothing much happens in the middle, just a snail. Let's fix that.",
                    at: Spot::Named("picture"),
                    see: PLAYER,
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "scroll",
                view: &[View::Seek(Start, 0), View::From(200)],
                needs: WHOLE,
                lines: &[Line {
                    text: "The film doesn't fit on screen. Drag this bar to the right until you see the grey part. Or hold Shift and scroll.",
                    or: Some((
                        Hidden("strip"),
                        "The film doesn't fit on screen. Hold Shift and scroll until you see the grey part.",
                        Spot::Named("Timeline"),
                    )),
                    at: Spot::Named("strip"),
                    see: CUTTING,
                    until: Any(&[Shown(Cut1), AllShown]),
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "fit",
                view: &[View::NotAll],
                needs: WHOLE,
                lines: &[Line {
                    text: "And this button shows the whole film at once.",
                    at: Spot::Button(Action::ZoomFit),
                    see: CUTTING,
                    until: AllShown,
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "rough",
                view: &[View::Fit, View::Seek(Start, 0)],
                needs: WHOLE,
                lines: &[Line {
                    text: "The grey part starts about here. Drag the line with the time on top to this spot. It's called the playhead: the player shows whatever moment it's on.",
                    at: Spot::Head(Rough),
                    see: CUTTING,
                    until: HeadAt(Rough),
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "zoom",
                view: &[View::Fit, View::Seek(Rough, 0)],
                needs: WHOLE,
                lines: &[Line {
                    text: "Hm, not quite. That one's on us, everything's too small to aim here. Zoom in: click the magnifier with the plus a few times, or hold [ctrl] and scroll.",
                    at: Spot::Button(Action::ZoomIn),
                    see: CUTTING,
                    until: Zoomed(400),
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "exact",
                view: &[View::Seek(Rough, 0), View::Reach(Cut1)],
                needs: WHOLE,
                lines: &[Line {
                    text: "Phew, much better. This is where the grey part really starts. Put the playhead here.",
                    at: Spot::Head(Cut1),
                    see: CUTTING,
                    until: Any(&[HeadAt(Cut1), Cut(Cut1)]),
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "split",
                needs: WHOLE,
                lines: &[
                    Line {
                        text: "Drag the playhead to where the grey part starts.",
                        at: Spot::Head(Cut1),
                        see: CUTTING,
                        until: Any(&[HeadAt(Cut1), Cut(Cut1)]),
                        ..LINE
                    },
                    Line { text: "Now cut. Press Split.", at: Spot::Button(Action::Split), see: CUTTING, until: Cut(Cut1), ..LINE },
                ],
                skip: &[Make::Cut(Cut1)],
                ..STEP
            },
            Told {
                key: "end",
                view: &[View::Seek(Cut1, 0), View::Reach(Cut2)],
                needs: &[Has(Day), Has(Night), Cut(Cut1)],
                lines: &[Line {
                    text: "Same again where the grey part ends. Playhead goes here.",
                    at: Spot::Head(Cut2),
                    see: CUTTING,
                    until: Any(&[HeadAt(Cut2), Cut(Cut2)]),
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "again",
                needs: &[Has(Day), Has(Night), Cut(Cut1)],
                lines: &[
                    Line {
                        text: "Same again where the grey part ends. Playhead goes here.",
                        at: Spot::Head(Cut2),
                        see: CUTTING,
                        until: Any(&[HeadAt(Cut2), Cut(Cut2)]),
                        ..LINE
                    },
                    Line { text: "And Split once more.", at: Spot::Button(Action::Split), see: CUTTING, until: Cut(Cut2), ..LINE },
                ],
                skip: &[Make::Cut(Cut2)],
                ..STEP
            },
            Told {
                key: "snail_last",
                view: &[View::Fit],
                needs: IN_THREE,
                lines: &[Line {
                    text: "You can swap pieces around. Drag the snail to the very end.",
                    at: Spot::Clip(Snail),
                    to: To::Time(FilmEnd),
                    see: CUTTING,
                    until: Last(Snail),
                    ..LINE
                }],
                skip: &[Make::Last(Snail)],
                ..STEP
            },
            Told {
                key: "night_first",
                view: &[View::Fit],
                needs: IN_THREE,
                lines: &[Line {
                    text: "And the night to the very front.",
                    at: Spot::Clip(Night),
                    to: To::Time(Start),
                    see: CUTTING,
                    until: First(Night),
                    ..LINE
                }],
                skip: &[Make::First(Night)],
                ..STEP
            },
            Told {
                key: "undo",
                needs: IN_THREE,
                lines: &[Line {
                    text: "Night, then day, then a snail. Funny, but it was better before. No worries, anything you do can be undone. Click the arrow back.",
                    at: Spot::Button(Action::Undo),
                    see: CUTTING,
                    until: First(Day),
                    ..LINE
                }],
                skip: &[Make::First(Day)],
                ..STEP
            },
            Told {
                key: "undo_by_key",
                needs: IN_THREE,
                lines: &[Line {
                    text: "Once more, this time with the keys: [undo].",
                    or: Some((NoKey(Action::Undo), "And once more.", Spot::Button(Action::Undo))),
                    at: Spot::Button(Action::Undo),
                    see: CUTTING,
                    until: Last(Night),
                    ..LINE
                }],
                skip: &[Make::First(Snail), Make::First(Day)],
                ..STEP
            },
            Told {
                key: "remove",
                view: &[View::Fit],
                needs: &[Has(Day), Has(Night), Cut(Cut1), Cut(Cut2)],
                lines: &[
                    Line {
                        text: "All right, enough fooling around. Let's lose the boring bit: click the snail.",
                        at: Spot::Clip(Snail),
                        see: CUTTING,
                        until: Any(&[Selected(Snail), Gone(Snail)]),
                        ..LINE
                    },
                    Line {
                        text: "And delete it. The rest closes up by itself.",
                        at: Spot::Button(Action::Delete),
                        see: CUTTING,
                        until: Gone(Snail),
                        ..LINE
                    },
                ],
                skip: &[Make::Remove(Snail)],
                ..STEP
            },
        ],
    },
    Part {
        name: "Music",
        steps: &[
            Told {
                key: "tracks",
                gives: &[Make::Put(Balloon)],
                view: &[View::Fit, View::Seek(Start, 130)],
                needs: &[Has(Balloon), Has(Day), Has(Night)],
                lines: &[Line {
                    text: "The timeline isn't just for video. Everything gets its own track: sound at the bottom, video in the middle, and whatever goes on top of it above. Like this balloon, we just put it there.",
                    at: Spot::Clip(Balloon),
                    see: CUTTING,
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "tune",
                view: &[View::Seek(Start, 0)],
                needs: WHOLE,
                lines: &[
                    Line {
                        text: "Speaking of sound, it's awfully quiet. How about some music? Open Sound.",
                        at: Spot::Tab("Sound"),
                        see: LIBRARY,
                        until: Any(&[Within("Sound", "sound", 1), Has(Tune)]),
                        ..LINE
                    },
                    Line {
                        text: "Drag the tune down to the very start of the film.",
                        at: Spot::File(Tune),
                        to: To::Time(Start),
                        see: LIBRARY,
                        until: Has(Tune),
                        ..LINE
                    },
                ],
                skip: &[Make::Put(Tune)],
                ..STEP
            },
            Told {
                key: "count_in",
                view: &[View::Fit, View::Seek(CountEnd, 0)],
                needs: &[Has(Tune)],
                lines: &[Line {
                    text: "It starts with a count-in, we don't need that. Grab the tune by its left edge and pull it to here.",
                    at: Spot::Left(Tune),
                    to: To::Time(CountEnd),
                    see: CUTTING,
                    until: Starts(Tune, CountEnd),
                    ..LINE
                }],
                skip: &[Make::Begin(Tune, CountEnd)],
                ..STEP
            },
            Told {
                key: "to_the_start",
                view: &[View::Fit, View::Seek(Start, 0)],
                needs: &[Has(Tune)],
                lines: &[Line {
                    text: "Now slide it back to the start.",
                    at: Spot::Clip(Tune),
                    to: To::Time(Start),
                    see: CUTTING,
                    until: Starts(Tune, Start),
                    ..LINE
                }],
                skip: &[Make::Move(Tune, Start)],
                ..STEP
            },
            Told {
                key: "too_long",
                view: &[View::Fit],
                needs: &[Has(Tune), Has(Day), Has(Night)],
                lines: &[Line {
                    text: "Whoops, the music's longer than the film! Pull its right edge back to where the film ends.",
                    at: Spot::Right(Tune),
                    to: To::Time(FilmEnd),
                    see: CUTTING,
                    until: Ends(Tune, FilmEnd),
                    ..LINE
                }],
                skip: &[Make::End(Tune, FilmEnd)],
                ..STEP
            },
        ],
    },
    Part {
        name: "Picture and text",
        steps: &[
            Told {
                key: "move",
                view: &[View::Pick(Balloon)],
                needs: &[Has(Balloon)],
                lines: &[
                    Line {
                        text: "Click the balloon.",
                        at: Spot::Seen(Balloon),
                        see: PLAYER,
                        until: Any(&[Selected(Balloon), Changed(Balloon, What::Place)]),
                        ..LINE
                    },
                    Line {
                        text: "That balloon's in an odd spot, isn't it? Drag it somewhere better in the player, next to the palm tree, say.",
                        at: Spot::Seen(Balloon),
                        see: PLAYER,
                        until: Changed(Balloon, What::Place),
                        ..LINE
                    },
                ],
                skip: &[Make::Place(Balloon, -0.12, -0.12, 0.45)],
                ..STEP
            },
            Told {
                key: "grow",
                view: &[View::Pick(Balloon)],
                needs: &[Has(Balloon)],
                lines: &[
                    Line {
                        text: "Click the balloon.",
                        at: Spot::Seen(Balloon),
                        see: PLAYER,
                        until: Any(&[Selected(Balloon), Changed(Balloon, What::Size)]),
                        ..LINE
                    },
                    Line {
                        text: "Still not right. It's a bit small. Pull a corner of the frame to make it bigger.",
                        at: Spot::Seen(Balloon),
                        see: PLAYER,
                        until: Changed(Balloon, What::Size),
                        ..LINE
                    },
                ],
                skip: &[Make::Place(Balloon, -0.12, -0.12, 0.9)],
                ..STEP
            },
            Told {
                key: "title",
                view: &[View::Seek(Start, 0)],
                needs: WHOLE,
                lines: &[
                    Line {
                        text: "There, that's it. Now the film needs a name. Open Text.",
                        at: Spot::Tab("Text"),
                        see: LIBRARY,
                        until: Any(&[Within("Text", "texts", 0), Has(Title)]),
                        ..LINE
                    },
                    Line {
                        text: "Click the Title style.",
                        at: Spot::Named("Title"),
                        lit: &["Title"],
                        see: LIBRARY,
                        until: Has(Title),
                        ..LINE
                    },
                ],
                skip: &[Make::Put(Title)],
                ..STEP
            },
            Told {
                key: "words",
                view: &[View::Pick(Title)],
                needs: &[Has(Title)],
                lines: &[Line {
                    text: "Double-click the text in the player and type a name.",
                    at: Spot::Seen(Title),
                    see: PLAYER,
                    until: Changed(Title, What::Words),
                    ..LINE
                }],
                ..STEP
            },
            Told {
                key: "style",
                view: &[View::Pick(Title), View::Details("Text")],
                needs: &[Has(Title)],
                lines: &[
                    Line {
                        text: "Click the text.",
                        at: Spot::Seen(Title),
                        see: DETAILS,
                        until: Any(&[Selected(Title), Changed(Title, What::Look)]),
                        ..LINE
                    },
                    Line {
                        text: "Open the Text tab.",
                        at: Spot::Details("Text"),
                        see: DETAILS,
                        until: Any(&[Details("Text"), Changed(Title, What::Look)]),
                        ..LINE
                    },
                    Line {
                        text: "You can make the letters look any way you like. Try another style.",
                        at: Spot::Named("styles"),
                        see: DETAILS,
                        until: Changed(Title, What::Look),
                        ..LINE
                    },
                ],
                ..STEP
            },
            Told {
                key: "colour",
                view: &[View::Pick(Title), View::Details("Text")],
                needs: &[Has(Title)],
                lines: &[
                    Line {
                        text: "Click the text.",
                        at: Spot::Seen(Title),
                        see: DETAILS,
                        until: Any(&[Selected(Title), Changed(Title, What::Colour)]),
                        ..LINE
                    },
                    Line {
                        text: "Open the Text tab.",
                        at: Spot::Details("Text"),
                        see: DETAILS,
                        until: Any(&[Details("Text"), Changed(Title, What::Colour)]),
                        ..LINE
                    },
                    Line {
                        text: "Now another colour.",
                        at: Spot::Named("text_colour"),
                        see: DETAILS,
                        until: Changed(Title, What::Colour),
                        ..LINE
                    },
                ],
                ..STEP
            },
            Told {
                key: "size",
                view: &[View::Pick(Title), View::Details("Text")],
                needs: &[Has(Title)],
                lines: &[
                    Line {
                        text: "Click the text.",
                        at: Spot::Seen(Title),
                        see: DETAILS,
                        until: Any(&[Selected(Title), Changed(Title, What::Letters)]),
                        ..LINE
                    },
                    Line {
                        text: "Open the Text tab.",
                        at: Spot::Details("Text"),
                        see: DETAILS,
                        until: Any(&[Details("Text"), Changed(Title, What::Letters)]),
                        ..LINE
                    },
                    Line {
                        text: "And make them bigger or smaller.",
                        at: Spot::Named("text_size"),
                        see: DETAILS,
                        until: Changed(Title, What::Letters),
                        ..LINE
                    },
                ],
                ..STEP
            },
        ],
    },
    Part {
        name: "Transitions and effects",
        steps: &[
            Told {
                key: "transition",
                view: &[View::Seek(Joint, -20), View::Around(Joint, 240)],
                needs: WHOLE,
                lines: &[
                    Line {
                        text: "The day stops so abruptly, and suddenly it's night. Let's add a transition: open Transitions.",
                        at: Spot::Tab("Transitions"),
                        see: LIBRARY,
                        until: Any(&[Tab("Transitions"), Changed(Night, What::Turn)]),
                        ..LINE
                    },
                    Line {
                        text: "Drag Dissolve onto the cut.",
                        at: Spot::Named("Dissolve"),
                        to: To::Time(Joint),
                        lit: &["Dissolve"],
                        see: LIBRARY,
                        until: Changed(Night, What::Turn),
                        ..LINE
                    },
                ],
                skip: &[Make::Turn(Night, "to_dissolve", 15)],
                ..STEP
            },
            Told {
                key: "longer",
                view: &[View::Around(Joint, 240)],
                needs: &[Has(Day), Has(Night), Changed(Night, What::Turn)],
                lines: &[Line {
                    text: "Blink and you miss it. Pull the edge of the transition to make it last longer.",
                    at: Spot::Turn(Night),
                    see: CUTTING,
                    until: Changed(Night, What::LongerTurn),
                    ..LINE
                }],
                skip: &[Make::Turn(Night, "to_dissolve", 45)],
                ..STEP
            },
            Told {
                key: "bright",
                view: &[View::Fit, View::Seek(Start, 130)],
                needs: WHOLE,
                lines: &[
                    Line {
                        text: "It all looks a bit flat. Let's add some mood: open Effects.",
                        at: Spot::Tab("Effects"),
                        see: LIBRARY,
                        until: Any(&[Tab("Effects"), Changed(Day, What::Effects)]),
                        ..LINE
                    },
                    Line {
                        text: "Drop something bright on the day, one of the highlighted ones.",
                        at: Spot::Named("Lens flare"),
                        to: To::Clip(Day),
                        lit: &["Lens flare", "Light leaks", "Light rays"],
                        see: LIBRARY,
                        until: Changed(Day, What::Effects),
                        ..LINE
                    },
                ],
                skip: &[Make::Effect(Day, "Lens flare")],
                ..STEP
            },
            Told {
                key: "dark",
                view: &[View::Fit, View::Seek(Joint, 100)],
                needs: WHOLE,
                lines: &[
                    Line {
                        text: "Open Effects.",
                        at: Spot::Tab("Effects"),
                        see: LIBRARY,
                        until: Any(&[Tab("Effects"), Changed(Night, What::Effects)]),
                        ..LINE
                    },
                    Line {
                        text: "And something dark on the night.",
                        at: Spot::Named("Vignette"),
                        to: To::Clip(Night),
                        lit: &["Vignette", "Rain", "Smoke"],
                        see: LIBRARY,
                        until: Changed(Night, What::Effects),
                        ..LINE
                    },
                ],
                skip: &[Make::Effect(Night, "Vignette")],
                ..STEP
            },
            Told {
                key: "heart",
                view: &[View::Seek(Joint, 120)],
                needs: WHOLE,
                lines: &[
                    Line {
                        text: "And a little love. Open Elements, then Emoji.",
                        at: Spot::Tab("Elements"),
                        see: LIBRARY,
                        until: Any(&[Tab("Elements"), Has(Heart)]),
                        ..LINE
                    },
                    Line {
                        text: "And a little love. Open Elements, then Emoji.",
                        at: Spot::Part("Emoji"),
                        see: LIBRARY,
                        until: Any(&[Within("Elements", "elements", 3), Has(Heart)]),
                        ..LINE
                    },
                    Line { text: "Click the heart.", at: Spot::Named(HEART), lit: &[HEART], see: LIBRARY, until: Has(Heart), ..LINE },
                ],
                skip: &[Make::Put(Heart)],
                ..STEP
            },
            Told {
                key: "appear",
                view: &[View::Pick(Heart), View::Animating(When::In)],
                needs: &[Has(Heart)],
                lines: &[
                    Line {
                        text: "Click the heart.",
                        at: Spot::Seen(Heart),
                        see: DETAILS,
                        until: Any(&[Selected(Heart), Changed(Heart, What::In)]),
                        ..LINE
                    },
                    Line {
                        text: "Give it a nice entrance: open Animation and pick one.",
                        at: Spot::Details("Animation"),
                        see: DETAILS,
                        until: Any(&[Details("Animation"), Changed(Heart, What::In)]),
                        ..LINE
                    },
                    Line {
                        text: "Give it a nice entrance: open Animation and pick one.",
                        at: Spot::Named("Pop"),
                        see: DETAILS,
                        until: Changed(Heart, What::In),
                        ..LINE
                    },
                ],
                skip: &[Make::Animate(Heart, When::In, MotionKind::Pop)],
                ..STEP
            },
            Told {
                key: "beat",
                view: &[View::Pick(Heart), View::Details("Animation")],
                needs: &[Has(Heart)],
                lines: &[
                    Line {
                        text: "Click the heart.",
                        at: Spot::Seen(Heart),
                        see: DETAILS,
                        until: Any(&[Selected(Heart), Changed(Heart, What::Loop)]),
                        ..LINE
                    },
                    Line {
                        text: "Give it a nice entrance: open Animation and pick one.",
                        at: Spot::Details("Animation"),
                        see: DETAILS,
                        until: Any(&[Details("Animation"), Changed(Heart, What::Loop)]),
                        ..LINE
                    },
                    Line {
                        text: "Now Loop: make it beat the whole time it's there.",
                        at: Spot::Part("Loop"),
                        see: DETAILS,
                        until: Any(&[Animating(When::Loop), Changed(Heart, What::Loop)]),
                        ..LINE
                    },
                    Line {
                        text: "Now Loop: make it beat the whole time it's there.",
                        at: Spot::Named("Heartbeat"),
                        see: DETAILS,
                        until: Changed(Heart, What::Loop),
                        ..LINE
                    },
                ],
                skip: &[Make::Animate(Heart, When::Loop, MotionKind::Heartbeat)],
                ..STEP
            },
        ],
    },
    Part {
        name: "The film",
        steps: &[Told {
            key: "watch",
            view: &[View::Fit, View::Seek(Start, 0)],
            needs: WHOLE,
            lines: &[Line { text: "Right, let's watch what we made.", at: Spot::Button(Action::Play), see: PLAYER, until: Played, ..LINE }],
            ..STEP
        }],
    },
];
