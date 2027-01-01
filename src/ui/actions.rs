use crate::model::*;
use crate::ui::tracing::Then;
use crate::ui::workspace::Panel;
use crate::ui::{Ask, Editor, theme};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Everything the editor can do by key, menu or button. One list, so all of it can be rebound.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
pub enum Action {
    New,
    NewThumbnail,
    Templates,
    Open,
    Projects,
    Save,
    SaveAs,
    Collect,
    SendTimeline,
    SaveTemplate,
    Import,
    ImportCaptions,
    Export,
    Settings,
    Plugins,
    Search,
    Tutorial,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    PasteSettings,
    MakeDefault,
    KeepInLibrary,
    ChangeToolbar,
    PlayerWindow,
    Duplicate,
    SelectAll,
    SelectAfter,
    SelectBefore,
    SelectAfterHere,
    SelectBeforeHere,
    SelectSameFile,
    SelectSameColor,
    SelectSameEffect,
    Deselect,
    MoveBack,
    MoveForward,
    MoveUp,
    MoveDown,
    StartBack,
    StartForward,
    EndBack,
    EndForward,
    Delete,
    RippleDelete,
    CloseGaps,
    CloseAllGaps,
    JoinCuts,
    AroundCut,
    BeforeAfter,
    ShowLost,
    MatchColour,
    Lift,
    Extract,
    Split,
    SplitScenes,
    FindFootage,
    FindLike,
    FindHighlights,
    RoughCut,
    FitSound,
    TrimStart,
    TrimEnd,
    Freeze,
    HideJump,
    SpeedCurve,
    TimeKeys,
    Capture,
    DetachAudio,
    SeparateSounds,
    SeparateSides,
    SplitSong,
    Group,
    Ungroup,
    PutTakes,
    NextTake,
    PrevTake,
    SpreadTakes,
    MakeCompound,
    TakeApart,
    OpenCompound,
    LeaveTimeline,
    MakeIndependent,
    Bake,
    Unbake,
    NewTimeline,
    Rename,
    OnOff,
    Crop,
    Track,
    TrackSurface,
    TrackBlur,
    CutOut,
    BehindPeople,
    SwapPlaces,
    AddText,
    AddAdjustment,
    AddCamera,
    Stand3D,
    Play,
    PlayBack,
    Stop,
    PlayForward,
    StepBack,
    StepForward,
    JumpBack,
    JumpForward,
    Start,
    End,
    PrevCut,
    NextCut,
    Marker,
    ClipMarker,
    PrevMarker,
    NextMarker,
    RangeIn,
    RangeOut,
    RangeClear,
    Loop,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    Snap,
    Magnetic,
    Link,
    Ripple,
    Blade,
    Select,
    Fullscreen,
    NextPart,
    PrevPart,
    MatchFrame,
    MatchBack,
    SourceInsert,
    SourceOverwrite,
    SourceEnd,
    Record,
    RecordScreen,
    SyncSound,
    MakeMulticam,
    FollowVoices,
    ShowCameras,
    Camera1,
    Camera2,
    Camera3,
    Camera4,
    Camera5,
    Camera6,
    Camera7,
    Camera8,
    Camera9,
    FindBeats,
    TapBeat,
    FindAlike,
    CutMarkers,
    PlaceMarkers,
    BeatsHalf,
    BeatsDouble,
    BeatsShift,
    BeatsClear,
    CutBeats,
    CutBeats2,
    CutBeats4,
    PlaceBeats,
    PlaceBeats2,
    PlaceBeats4,
    FitMusic,
    ShowTones,
    ShowLoudness,
    ShowScopes,
    ShowHistory,
    ScrubSound,
    ShowTwice,
    CopyCredits,
    ShowPacks,
    FillRoom,
    ShowPrompter,
    ShowCaptions,
    ShowTranscript,
    Beep,
    Listen,
    ReadAloud,
    PrompterRun,
    PrompterBack,
    PrompterNext,
}

impl Action {
    pub const ALL: &'static [Action] = {
        use Action::*;
        &[
            New,
            NewThumbnail,
            Templates,
            Open,
            Projects,
            Save,
            SaveAs,
            Collect,
            SendTimeline,
            SaveTemplate,
            Import,
            ImportCaptions,
            Export,
            Settings,
            Plugins,
            Search,
            Tutorial,
            Undo,
            Redo,
            Cut,
            Copy,
            Paste,
            PasteSettings,
            MakeDefault,
            KeepInLibrary,
            ChangeToolbar,
            PlayerWindow,
            Duplicate,
            SelectAll,
            SelectAfter,
            SelectBefore,
            SelectAfterHere,
            SelectBeforeHere,
            SelectSameFile,
            SelectSameColor,
            SelectSameEffect,
            Deselect,
            MoveBack,
            MoveForward,
            MoveUp,
            MoveDown,
            StartBack,
            StartForward,
            EndBack,
            EndForward,
            Delete,
            RippleDelete,
            CloseGaps,
            CloseAllGaps,
            JoinCuts,
            AroundCut,
            BeforeAfter,
            FindHighlights,
            RoughCut,
            FitSound,
            ShowLost,
            MatchColour,
            Lift,
            Extract,
            Split,
            SplitScenes,
            FindFootage,
            FindLike,
            TrimStart,
            TrimEnd,
            Freeze,
            HideJump,
            SpeedCurve,
            TimeKeys,
            Capture,
            DetachAudio,
            SeparateSounds,
            SeparateSides,
            SplitSong,
            Group,
            Ungroup,
            PutTakes,
            NextTake,
            PrevTake,
            SpreadTakes,
            MakeCompound,
            TakeApart,
            OpenCompound,
            LeaveTimeline,
            MakeIndependent,
            Bake,
            Unbake,
            NewTimeline,
            Rename,
            OnOff,
            Crop,
            Track,
            TrackSurface,
            TrackBlur,
            CutOut,
            BehindPeople,
            SwapPlaces,
            AddText,
            AddAdjustment,
            AddCamera,
            Stand3D,
            Play,
            PlayBack,
            Stop,
            PlayForward,
            StepBack,
            StepForward,
            JumpBack,
            JumpForward,
            Start,
            End,
            PrevCut,
            NextCut,
            Marker,
            ClipMarker,
            PrevMarker,
            NextMarker,
            RangeIn,
            RangeOut,
            RangeClear,
            Loop,
            ZoomIn,
            ZoomOut,
            ZoomFit,
            Snap,
            Magnetic,
            Link,
            Ripple,
            Blade,
            Select,
            Fullscreen,
            NextPart,
            PrevPart,
            MatchFrame,
            MatchBack,
            SourceInsert,
            SourceOverwrite,
            SourceEnd,
            Record,
            RecordScreen,
            SyncSound,
            MakeMulticam,
            FollowVoices,
            ShowCameras,
            Camera1,
            Camera2,
            Camera3,
            Camera4,
            Camera5,
            Camera6,
            Camera7,
            Camera8,
            Camera9,
            FindBeats,
            TapBeat,
            FindAlike,
            CutMarkers,
            PlaceMarkers,
            BeatsHalf,
            BeatsDouble,
            BeatsShift,
            BeatsClear,
            CutBeats,
            CutBeats2,
            CutBeats4,
            PlaceBeats,
            PlaceBeats2,
            PlaceBeats4,
            FitMusic,
            ShowTones,
            ShowLoudness,
            ShowScopes,
            ShowHistory,
            ScrubSound,
            ShowTwice,
            CopyCredits,
            ShowPacks,
            FillRoom,
            ShowPrompter,
            ShowCaptions,
            ShowTranscript,
            Beep,
            Listen,
            ReadAloud,
            PrompterRun,
            PrompterBack,
            PrompterNext,
        ]
    };

    pub const CAMERAS: [Action; 9] = {
        use Action::*;
        [Camera1, Camera2, Camera3, Camera4, Camera5, Camera6, Camera7, Camera8, Camera9]
    };

    /// its name in the language of the window, `info` has the English one
    pub fn name(self) -> &'static str {
        t!(self.info().0)
    }
    /// name and default keys
    pub fn info(self) -> (&'static str, &'static str) {
        match self {
            Action::New => ("New project", "Ctrl+N"),
            Action::NewThumbnail => ("New thumbnail", ""),
            Action::Templates => ("New from a template", ""),
            Action::SaveTemplate => ("Save as a template", ""),
            Action::Open => ("Open project", "Ctrl+O"),
            Action::Projects => ("All projects", "Ctrl+Shift+O"),
            Action::Save => ("Save", "Ctrl+S"),
            Action::SaveAs => ("Save as", "Ctrl+Alt+S"),
            Action::Collect => ("Collect files", ""),
            Action::SendTimeline => ("Timeline for another editor", ""),
            Action::Import => ("Import media", "Ctrl+I"),
            Action::ImportCaptions => ("Import captions", ""),
            Action::Export => ("Export", "Ctrl+E"),
            Action::Settings => ("Settings", "Ctrl+Comma"),
            Action::Plugins => ("Plugins for sound", ""),
            Action::Search => ("Search everything", "Ctrl+P"),
            Action::Tutorial => ("Tutorial", ""),
            Action::Undo => ("Undo", "Ctrl+Z"),
            Action::Redo => ("Redo", "Ctrl+Shift+Z"),
            Action::Cut => ("Cut", "Ctrl+X"),
            Action::Copy => ("Copy", "Ctrl+C"),
            Action::Paste => ("Paste", "Ctrl+V"),
            Action::PasteSettings => ("Paste settings only", "Ctrl+Alt+V"),
            Action::MakeDefault => ("Default for new clips", ""),
            Action::KeepInLibrary => ("Keep in the library", ""),
            Action::ChangeToolbar => ("Change the toolbar", ""),
            Action::PlayerWindow => ("Player in a window of its own", ""),
            Action::Duplicate => ("Duplicate", "Ctrl+D"),
            Action::SelectAll => ("Select all", "Ctrl+A"),
            Action::SelectAfter => ("Select everything after the playhead", "Y"),
            Action::SelectBefore => ("Select everything before the playhead", "Shift+Y"),
            Action::SelectAfterHere => ("Select after the playhead on this track", "Alt+Y"),
            Action::SelectBeforeHere => ("Select before the playhead on this track", "Shift+Alt+Y"),
            Action::SelectSameFile => ("Select clips from the same file", ""),
            Action::SelectSameColor => ("Select clips with the same colour", ""),
            Action::SelectSameEffect => ("Select clips with the same effect", ""),
            Action::Deselect => ("Deselect all", "Escape"),
            Action::MoveBack => ("Move the clip earlier", "Ctrl+Left"),
            Action::MoveForward => ("Move the clip later", "Ctrl+Right"),
            Action::MoveUp => ("Move the clip one track up", "Ctrl+Shift+Up"),
            Action::MoveDown => ("Move the clip one track down", "Ctrl+Shift+Down"),
            Action::StartBack => ("Start the clip one frame earlier", "Ctrl+Shift+Left"),
            Action::StartForward => ("Start the clip one frame later", "Ctrl+Shift+Right"),
            Action::EndBack => ("End the clip one frame earlier", "Shift+Alt+Left"),
            Action::EndForward => ("End the clip one frame later", "Shift+Alt+Right"),
            Action::Delete => ("Delete", "Delete"),
            Action::RippleDelete => ("Delete and close the gap", "Ctrl+Shift+D"),
            Action::CloseGaps => ("Close the gaps on this track", "Alt+G"),
            Action::CloseAllGaps => ("Close the gaps in all tracks", "Shift+G"),
            Action::JoinCuts => ("Take away cuts that cut nothing", ""),
            Action::ShowLost => ("Show what is burnt or black", ""),
            Action::BeforeAfter => ("Before and after the effects, side by side", ""),
            Action::AroundCut => ("Play around the cut, again and again", "Shift+Space"),
            Action::MatchColour => ("Match the colours to the clip beside it", ""),
            Action::Lift => ("Remove the range, leave a gap", "Semicolon"),
            Action::Extract => ("Remove the range and close the gap", "Quote"),
            Action::Split => ("Split at playhead", "Ctrl+B"),
            Action::SplitScenes => ("Split at scene changes", ""),
            Action::FindFootage => ("Find footage by describing it", ""),
            Action::FindLike => ("Find footage like this", ""),
            Action::FindHighlights => ("Find highlights", ""),
            Action::RoughCut => ("Make a rough cut", ""),
            Action::FitSound => ("Add a fitting sound", ""),
            Action::TrimStart => ("Trim start to playhead", "Q"),
            Action::TrimEnd => ("Trim end to playhead", "W"),
            Action::Freeze => ("Freeze frame", "Shift+F"),
            Action::HideJump => ("Hide the jump at the selected cuts", ""),
            Action::SpeedCurve => ("Speed curve on the clip", "Ctrl+Shift+V"),
            Action::TimeKeys => ("Keyframes for the time", "Ctrl+Alt+T"),
            Action::Capture => ("Record a movement by hand", ""),
            Action::DetachAudio => ("Detach sound", "Ctrl+Shift+S"),
            Action::SeparateSounds => ("Separate sound tracks", "Ctrl+Shift+T"),
            Action::SeparateSides => ("Separate left and right", "Ctrl+Shift+L"),
            Action::SplitSong => ("Split the song", ""),
            Action::Group => ("Group", "Ctrl+G"),
            Action::Ungroup => ("Ungroup", "Ctrl+Shift+G"),
            Action::PutTakes => ("Put together as takes", ""),
            Action::NextTake => ("Next take", "Alt+Right"),
            Action::PrevTake => ("Previous take", "Alt+Left"),
            Action::SpreadTakes => ("Make the takes clips again", ""),
            Action::MakeCompound => ("Make a compound clip", "Ctrl+Alt+G"),
            Action::TakeApart => ("Take the compound clip apart", "Ctrl+Shift+Alt+G"),
            Action::OpenCompound => ("Open the compound clip", "Ctrl+Down"),
            Action::LeaveTimeline => ("Back to the outer timeline", "Ctrl+Up"),
            Action::Bake => ("Bake for smooth playback", ""),
            Action::Unbake => ("Unpack the baked clip", ""),
            Action::MakeIndependent => ("Give the compound clip a timeline of its own", ""),
            Action::NewTimeline => ("New timeline", ""),
            Action::Rename => ("Rename the clip", "F2"),
            Action::OnOff => ("Switch the clip on or off", "V"),
            Action::Crop => ("Crop in the player", ""),
            Action::Track => ("Follow something in the video", ""),
            Action::TrackSurface => ("Follow a surface with four corners", ""),
            Action::TrackBlur => ("Hide a face or a number plate", ""),
            Action::CutOut => ("Remove the background", ""),
            Action::BehindPeople => ("Put behind the people in the video", ""),
            Action::SwapPlaces => ("Swap two clips", ""),
            Action::AddText => ("Add text", "Ctrl+T"),
            Action::AddAdjustment => ("Add adjustment layer", "Ctrl+Alt+A"),
            Action::AddCamera => ("Add camera", "Ctrl+Alt+C"),
            Action::Stand3D => ("3D on or off", "Ctrl+Alt+3"),
            Action::Play => ("Play or pause", "Space"),
            Action::PlayBack => ("Play backwards, faster each press", "J"),
            Action::Stop => ("Stop", "K"),
            Action::PlayForward => ("Play forwards, faster each press", "L"),
            Action::StepBack => ("One frame back", "Left"),
            Action::StepForward => ("One frame forward", "Right"),
            Action::JumpBack => ("One second back", "Shift+Left"),
            Action::JumpForward => ("One second forward", "Shift+Right"),
            Action::Start => ("Go to start", "Home"),
            Action::End => ("Go to end", "End"),
            Action::PrevCut => ("Previous cut", "Up"),
            Action::NextCut => ("Next cut", "Down"),
            Action::Marker => ("Add marker", "M"),
            Action::ClipMarker => ("Add marker to the clip", "Shift+M"),
            Action::PrevMarker => ("Previous marker", "Shift+Up"),
            Action::NextMarker => ("Next marker", "Shift+Down"),
            Action::RangeIn => ("Range starts here", "I"),
            Action::RangeOut => ("Range ends here", "O"),
            Action::RangeClear => ("Clear range", "Shift+X"),
            Action::Loop => ("Loop playback", "Ctrl+L"),
            Action::ZoomIn => ("Zoom in", "Ctrl+Equals"),
            Action::ZoomOut => ("Zoom out", "Ctrl+Minus"),
            Action::ZoomFit => ("Fit the timeline", "Shift+Z"),
            Action::Snap => ("Snapping", "N"),
            Action::Magnetic => ("Magnetic main track", "P"),
            Action::Link => ("Clips follow the main track", "Backtick"),
            Action::Ripple => ("Ripple trims", "R"),
            Action::Blade => ("Blade: click to cut", "B"),
            Action::Select => ("Select", "A"),
            Action::Fullscreen => ("Fullscreen preview", "Ctrl+F"),
            Action::NextPart => ("Keyboard to the next part of the window", "F6"),
            Action::PrevPart => ("Keyboard to the part of the window before", "Shift+F6"),
            Action::MatchFrame => ("Show this frame in Source", "F"),
            Action::MatchBack => ("Find the source frame on the timeline", "Alt+F"),
            Action::SourceInsert => ("Insert the source, later clips make room", "Comma"),
            Action::SourceOverwrite => ("Overwrite with the source", "Period"),
            Action::SourceEnd => ("Add the source at the end", "E"),
            Action::Record => ("Record your voice", "Ctrl+Shift+R"),
            Action::RecordScreen => ("Record the screen", "Ctrl+F9"),
            Action::SyncSound => ("Line up by sound", ""),
            Action::MakeMulticam => ("Multicam: sync several cameras", "Ctrl+Alt+M"),
            Action::FollowVoices => ("Switch cameras to whoever is speaking", ""),
            Action::ShowCameras => ("All cameras in the player", "0"),
            Action::Camera1 => ("Camera 1", "1"),
            Action::Camera2 => ("Camera 2", "2"),
            Action::Camera3 => ("Camera 3", "3"),
            Action::Camera4 => ("Camera 4", "4"),
            Action::Camera5 => ("Camera 5", "5"),
            Action::Camera6 => ("Camera 6", "6"),
            Action::Camera7 => ("Camera 7", "7"),
            Action::Camera8 => ("Camera 8", "8"),
            Action::Camera9 => ("Camera 9", "9"),
            Action::FindBeats => ("Find the beats of the music", "Shift+B"),
            Action::TapBeat => ("Tap the beat while it plays", "T"),
            Action::FindAlike => ("Find sounds like this", "Shift+T"),
            Action::CutMarkers => ("Cut at every marker", ""),
            Action::PlaceMarkers => ("One clip per marker", ""),
            Action::BeatsHalf => ("Half as many beats", ""),
            Action::BeatsDouble => ("Twice as many beats", ""),
            Action::BeatsShift => ("Shift the beats by half a beat", ""),
            Action::BeatsClear => ("Remove the beats", ""),
            Action::CutBeats => ("Cut at every beat", ""),
            Action::CutBeats2 => ("Cut at every 2nd beat", ""),
            Action::CutBeats4 => ("Cut at every 4th beat", ""),
            Action::PlaceBeats => ("One clip per beat", ""),
            Action::PlaceBeats2 => ("One clip every 2 beats", ""),
            Action::PlaceBeats4 => ("One clip every 4 beats", ""),
            Action::FitMusic => ("Fit the music to a length", ""),
            Action::ShowTones => ("Tones: look at the sound and repair it", ""),
            Action::ShowLoudness => ("Loudness over time", ""),
            Action::ShowScopes => ("Scopes: measure the colours", ""),
            Action::ShowHistory => ("History of all steps", "Ctrl+Alt+Z"),
            Action::ScrubSound => ("Hear the sound while moving the playhead", "Shift+S"),
            Action::ShowTwice => ("Mark repeated shots and cuts that cut nothing", ""),
            Action::CopyCredits => ("Copy the credits", ""),
            Action::ShowPacks => ("What others share", ""),
            Action::FillRoom => ("Fill with room tone", "Alt+R"),
            Action::ShowPrompter => ("Teleprompter", ""),
            Action::ShowCaptions => ("Captions", "Alt+C"),
            Action::ShowTranscript => ("Transcript", "Alt+T"),
            Action::Beep => ("Beep over the selected words", ""),
            Action::Listen => ("Captions from speech", ""),
            Action::ReadAloud => ("Text to speech", ""),
            Action::PrompterRun => ("Teleprompter: run or stop", "Alt+P"),
            Action::PrompterBack => ("Teleprompter: previous sentence", "Alt+Up"),
            Action::PrompterNext => ("Teleprompter: next sentence", "Alt+Down"),
        }
    }

    /// what people from other editors call it, for the search
    pub fn words(self) -> &'static str {
        match self {
            Action::Import => "add load bring files media footage",
            Action::ImportCaptions | Action::ShowCaptions => "subtitles srt vtt",
            Action::ShowTranscript => "text words speech edit cut by text transcribe filler um silence pauses clean swear",
            Action::Beep => "censor bleep swear profanity hide mute transcript",
            Action::Listen => "auto automatic captions subtitles transcribe transcript recognition recognise whisper voice text",
            Action::SendTimeline => {
                "premiere davinci resolve final cut pro fcp edl xml fcpxml otio aaf interchange send to round trip conform export project"
            }
            Action::Collect => "archive copy gather package consolidate backup media another computer",
            Action::Bake | Action::Unbake => "render cache in place replace flatten prerender freeze lag slow heavy smooth",
            Action::ReadAloud => "tts read aloud voice over voiceover narrator say speak robot ai",
            Action::Export => "render deliver save video share publish",
            Action::Settings => "preferences options",
            Action::Plugins => "vst vst2 vst3 clap audio effects manager scan",
            Action::Tutorial => "help learn how to start guide tour introduction lesson example",
            Action::PasteSettings => "attributes effects copy grade",
            Action::PlayerWindow => "second screen monitor float undock detach preview external",
            Action::ChangeToolbar => "customise buttons icons order timeline",
            Action::KeepInLibrary => "save own sticker logo music sound reuse favourite favorite yours",
            Action::MakeDefault => "make this the default standard usual preset start values",
            Action::Duplicate => "clone",
            Action::SelectSameFile => "source media",
            Action::SelectSameColor => "color label",
            Action::SelectSameEffect => "shared effects audio video",
            Action::ShowLost => "zebra clipping overexposed underexposed highlights shadows false colour color",
            Action::BeforeAfter => "compare original without effects grade wipe",
            Action::AroundCut => "loop repeat preview edit trim playback",
            Action::MatchColour => "color colour grade same look camera similar copy tone balance",
            Action::JoinCuts => "through edits join clips heal merge unsplit",
            Action::ShowTwice => "duplicate frame markers through edits twice same",
            Action::RippleDelete => "extract ripple",
            Action::MoveBack | Action::MoveForward | Action::MoveUp | Action::MoveDown => {
                "nudge drag without mouse keyboard frame left right track"
            }
            Action::StartBack | Action::StartForward | Action::EndBack | Action::EndForward => {
                "nudge trim edge without mouse keyboard frame"
            }
            Action::NextPart | Action::PrevPart => "focus panel without mouse accessibility tab",
            Action::Lift | Action::Extract => "in out cut",
            Action::Split => "cut slice scissors add edit",
            Action::FindFootage => "describe seen content visual media intelligence intellisearch ai smart scene",
            Action::FindLike => "similar shots same looks alike more picture visual search ai",
            Action::SplitScenes => "scene edit detection shots detect cut finished video automatic",
            Action::RoughCut => {
                "rough cut montage automatic auto edit ai song music beat first draft assemble footage clips shorts reels template"
            }
            Action::FitSound => "sound effect sfx whoosh swoosh hit impact boom riser click pop suggest matching",
            Action::FindHighlights => {
                "highlights best moments stream vod twitch shorts short clips reels tiktok vertical loud funny auto automatic ai"
            }
            Action::Blade => "razor knife scissors tool",
            Action::Select => "selection pointer tool",
            Action::TrimStart => "ripple top head previous edit",
            Action::TrimEnd => "ripple tail next edit",
            Action::Freeze => "hold still stop",
            Action::HideJump => "morph cut smooth flow jump cut interview seamless",
            Action::SpeedCurve => "time remapping ramp velocity slow motion",
            Action::TimeKeys => "time remapping keyframe",
            Action::Capture => "motion sketch gesture path keyframes",
            Action::DetachAudio => "unlink separate extract audio",
            Action::SeparateSounds => "audio channels unlink",
            Action::SplitSong => "stems separate voice vocals music instrumental karaoke acapella remove singing",
            Action::Group => "link",
            Action::Ungroup => "unlink",
            Action::PutTakes | Action::NextTake | Action::PrevTake | Action::SpreadTakes => {
                "audition take selector alternative versions stack best try"
            }
            Action::MakeCompound => "nest nested sequence precompose merge",
            Action::TakeApart => "unnest decompose break",
            Action::NewTimeline => "sequence composition",
            Action::OnOff => "enable disable hide",
            Action::Crop => "cut edges trim",
            Action::Track => "tracking motion track tracker face person car attach",
            Action::TrackBlur => "censor pixelate privacy tracking moving",
            Action::CutOut => "auto cutout cut out person matte without green screen",
            Action::BehindPeople => "title text between person and background depth in front",
            Action::TrackSurface => "tracking planar corner pin screen replace phone sign wall",
            Action::AddText => "title type caption",
            Action::AddAdjustment => "effect on all everything below timeline clip of its own track",
            Action::Stand3D => "layer space",
            Action::Marker | Action::ClipMarker => "bookmark flag",
            Action::RangeIn => "mark in point",
            Action::RangeOut => "mark out point",
            Action::Loop => "repeat",
            Action::ZoomFit => "zoom sequence all",
            Action::Snap => "magnet",
            Action::Magnetic => "gaps ripple",
            Action::Link => "linked selection attached",
            Action::Ripple => "tool edit",
            Action::Fullscreen => "cinema maximise",
            Action::MatchBack => "reverse match frame",
            Action::MatchFrame => "match frame",
            Action::SourceInsert | Action::SourceOverwrite => "three point edit",
            Action::Record => "voiceover voice over microphone narration",
            Action::RecordScreen => "capture screencast screen recorder desktop obs game",
            Action::SyncSound => "synchronise synchronize audio multicam",
            Action::MakeMulticam => "multi camera multi-camera angles sync synchronise synchronize timecode",
            Action::FollowVoices => "multicam automatic auto cut switch podcast interview talk speaker",
            Action::ShowCameras => "multicam angles viewer wall grid",
            Action::FindBeats => "bpm tempo detect",
            Action::FitMusic => "remix retime song",
            Action::ShowScopes => "waveform vectorscope parade histogram lumetri",
            Action::ShowTones => "spectrogram spectral",
            Action::ShowLoudness => "lufs meter",
            Action::ShowHistory => "undo list",
            Action::NewThumbnail => "cover poster snapshot",
            Action::Templates | Action::SaveTemplate => "capcut preset slots placeholder reuse",
            Action::FillRoom => "room tone",
            Action::ShowPacks => "packs community free download share stickers sounds effects luts templates",
            Action::CopyCredits => "freesound sounds stickers attribution licence author description",
            Action::ShowPrompter => "script",
            _ => "",
        }
    }
}

impl Editor {
    pub fn act(&mut self, a: Action) {
        crate::crash::doing(a.info().0);
        if self.devices.end_turn() {
            self.commit();
        }
        if crate::ui::timeline::nudge(self, a) {
            return;
        }
        if a == Action::Paste {
            return self.paste_latest();
        }
        if self.highlights_act(a) || self.source_focus && self.source_act(a) || self.keys_act(a) || self.mask_act(a) {
            return;
        }
        let head = self.head();
        let second = self.p.fps.f64().round() as i64;
        match a {
            Action::NextPart | Action::PrevPart => crate::ui::reach::go_to_part(&self.ctx, a == Action::PrevPart),
            // `timeline::nudge` does them
            Action::MoveBack | Action::MoveForward | Action::MoveUp | Action::MoveDown => {}
            Action::StartBack | Action::StartForward | Action::EndBack | Action::EndForward => {}
            Action::New => self.new_project(),
            Action::NewThumbnail => self.new_thumbnail(),
            Action::Templates => self.show_templates(),
            Action::SaveTemplate => self.save_template(),
            Action::Open => self.ask(Ask::Open),
            Action::Projects => self.all_projects(),
            Action::Save => self.save(),
            Action::SaveAs => self.ask(Ask::SaveAs),
            Action::Collect => self.collect_files(),
            Action::SendTimeline => self.send_timeline(),
            Action::Import => self.ask(Ask::Import),
            Action::ImportCaptions => self.ask(Ask::Captions),
            Action::Export => self.show_export = true,
            Action::Settings => self.show_settings = true,
            Action::Plugins => self.plugins.shows = true,
            Action::Search => self.search = Some(Default::default()),
            Action::Tutorial => self.tutorial.list = true,
            Action::Undo if self.alike_back() => {}
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::Cut => {
                self.copy();
                let sel = self.selected();
                self.edit().delete(&sel, false);
            }
            Action::Copy => self.copy(),
            Action::Paste => {} // see above
            Action::PasteSettings => crate::ui::inspector::attributes::ask(self),
            Action::PlayerWindow => self.float_panel = Some(Panel::Player),
            Action::ChangeToolbar => crate::ui::timeline::change_toolbar(&self.ctx),
            Action::KeepInLibrary => crate::ui::library::yours::keep_clips(self),
            Action::MakeDefault => crate::ui::inspector::attributes::ask_default(self),
            // `copy` would leave the clipboard as it is, and something else be pasted
            Action::Duplicate if self.selected().is_empty() => {}
            Action::Duplicate => {
                self.copy();
                let end = self.selected().iter().filter_map(|id| self.p.clip(*id)).map(|c| c.end()).max();
                self.paste(end.unwrap_or(head));
            }
            Action::SelectAll => self.sel = self.selectable().map(|c| c.id).collect(),
            Action::SelectSameFile | Action::SelectSameColor | Action::SelectSameEffect => self.select_same(a),
            Action::SelectAfter | Action::SelectBefore | Action::SelectAfterHere | Action::SelectBeforeHere => {
                let after = matches!(a, Action::SelectAfter | Action::SelectAfterHere);
                let here = matches!(a, Action::SelectAfterHere | Action::SelectBeforeHere).then(|| self.p.tracks_of(&self.sel));
                self.sel = self.p.beside(head, after, here.as_ref());
            }
            // the same key closes menus, that is enough for one press
            Action::Deselect if eframe::egui::Popup::is_any_open(&self.ctx) => {}
            Action::Deselect if self.alike_close() => {}
            Action::Deselect if self.picked.forget() | self.typing.take().is_some() => {}
            Action::Deselect if self.files.start.open => self.leave_start(),
            Action::Deselect if self.cropping => self.cropping = false,
            Action::Deselect => {
                self.sel.clear();
                self.fullscreen = false;
                self.blade = false;
            }
            Action::Delete | Action::RippleDelete => {
                let sel = self.selected();
                self.edit().delete(&sel, a == Action::RippleDelete);
                self.sel.clear();
            }
            Action::CloseGaps => {
                let on = self.p.tracks_of(&self.sel);
                let p = self.edit();
                if on.into_iter().map(|t| p.close_gaps(t)).sum::<usize>() == 0 {
                    self.say("There are no gaps on this track");
                }
            }
            Action::CloseAllGaps => {
                if self.edit().close_all_gaps() == 0 {
                    self.say("There is no moment without a clip. Right click a gap to close it on its track");
                }
            }
            Action::Lift | Action::Extract => {
                let Some(range) = self.p.range else {
                    let key = |a| self.key(a);
                    let (from, to) = (key(Action::RangeIn), key(Action::RangeOut));
                    return self.say(tf!("Mark a range first: {from} where it starts, {to} where it ends"));
                };
                let p = self.edit();
                let closed = p.take_out(range, a == Action::Extract);
                p.range = None;
                if closed && a == Action::Lift {
                    self.say("The magnet closed the gap. Switch it off to keep one");
                }
                self.seek(range.0);
            }
            Action::Split => {
                for id in self.under_head(head) {
                    self.edit().split(id, head);
                }
            }
            Action::SplitScenes => self.split_scenes(),
            Action::FindFootage => self.find_footage(None),
            Action::FindLike => self.find_like(),
            Action::FindHighlights => self.find_highlights(),
            Action::RoughCut => self.rough_cut(),
            Action::FitSound => self.fit_sound(),
            Action::TrimStart | Action::TrimEnd => {
                for id in self.under_head(head) {
                    let ripple = self.ripple;
                    if a == Action::TrimStart { self.edit().trim_start(id, head, ripple) } else { self.edit().trim_end(id, head, ripple) }
                }
            }
            Action::Freeze => {
                for id in self.under_head(head) {
                    if let Some(new) = self.edit().freeze(id, head, second * 2) {
                        self.sel = [new].into();
                    }
                }
            }
            Action::HideJump => self.hide_selected_jumps(),
            Action::SpeedCurve | Action::TimeKeys => {
                let ids: Vec<Id> = if self.sel.is_empty() { self.under_head(head) } else { self.selected().into_iter().collect() };
                let p = self.edit();
                for id in ids.iter() {
                    if a == Action::SpeedCurve { p.start_ramp(*id) } else { p.remap(*id) }
                }
                self.show_keys |= a == Action::TimeKeys;
                self.sel.extend(ids);
            }
            Action::Capture => self.capture = !self.capture,
            Action::DetachAudio | Action::SeparateSounds | Action::SeparateSides => {
                let ids: Vec<Id> = if self.sel.is_empty() { self.under_head(head) } else { self.selected().into_iter().collect() };
                for id in ids {
                    let p = self.edit();
                    // the picture and its detached sound are both selected, only one of them is heard
                    if p.clip(id).is_none_or(|c| c.muted) {
                        continue;
                    }
                    match a {
                        Action::DetachAudio => p.detach_audio(id),
                        Action::SeparateSounds => p.separate_sounds(id),
                        _ => p.separate_sides(id),
                    }
                }
            }
            Action::Group | Action::Ungroup => {
                let sel = self.selected();
                let p = self.edit();
                let g = (a == Action::Group).then(|| p.id());
                for id in sel {
                    if let Some(c) = p.clip_mut(id) {
                        c.group = g;
                    }
                }
            }
            Action::PutTakes | Action::NextTake | Action::PrevTake | Action::SpreadTakes => self.take_act(a),
            Action::MakeCompound
            | Action::TakeApart
            | Action::OpenCompound
            | Action::LeaveTimeline
            | Action::MakeIndependent
            | Action::NewTimeline => self.line_act(a),
            Action::Bake | Action::Unbake => self.bake_act(a),
            Action::Rename => {
                if self.sel.is_empty() {
                    self.sel = self.under_head(head).into_iter().take(1).collect();
                }
                self.show_panel = Some(Panel::Details);
                self.focus_name = !self.sel.is_empty();
            }
            Action::Crop if self.cropping => self.cropping = false,
            Action::Crop => {
                let Some(&id) = self.sel.first().or(self.under_head(head).first()) else {
                    return self.say("Select the clip to crop, or move the playhead over it");
                };
                let Some(c) = self.p.clip(id) else { return };
                self.open_tab = Some(if matches!(c.kind, Kind::Media(_)) { "Video" } else { "Position" });
                // the edges are in the player only while the clip is
                if !(c.start..c.end()).contains(&head) {
                    self.seek(c.start);
                }
                (self.sel, self.start_crop, self.show_panel) = ([id].into(), true, Some(Panel::Details));
            }
            Action::Track => self.track_something(false, Then::Nothing),
            Action::TrackSurface => self.track_something(true, Then::Nothing),
            Action::TrackBlur => self.track_something(false, Then::Hide),
            Action::CutOut => {
                let sel = if self.sel.is_empty() { self.under_head(head).into_iter().collect() } else { self.selected() };
                let ids: BTreeSet<Id> =
                    sel.into_iter().filter(|id| self.p.clip(*id).is_some_and(|c| self.p.film_of(c).is_some())).collect();
                if ids.is_empty() {
                    return self.say(
                        "Select a video or a photo first, or move the playhead over one. In a compound clip, put it on the videos inside",
                    );
                }
                let kind = EffectKind::find("people").unwrap();
                let has = |c: &Clip| c.effects.iter().any(|e| e.kind == kind.key);
                for id in &ids {
                    // twice would be of no use, but the panel shows how far it is
                    if !self.p.clip(*id).is_some_and(has)
                        && let Some(c) = self.edit().clip_mut(*id)
                    {
                        c.add_effect(kind);
                    }
                }
                self.go_see(&ids);
                (self.sel, self.open_tab, self.show_panel) = (ids, Some(crate::ui::inspector::effects::TAB), Some(Panel::Details));
            }
            Action::BehindPeople => {
                let ids = self.selected();
                let p = self.edit();
                let new: BTreeSet<Id> = ids.iter().flat_map(|id| p.put_behind_people(*id)).collect();
                if new.is_empty() {
                    return self.say("Select a title or a picture that lies above a video");
                }
                self.go_see(&ids);
                (self.sel, self.open_tab, self.show_panel) = (new, Some(crate::ui::inspector::effects::TAB), Some(Panel::Details));
            }
            Action::SwapPlaces => self.swap_places(),
            Action::OnOff => {
                let ids: BTreeSet<Id> = if self.sel.is_empty() { self.under_head(head).into_iter().collect() } else { self.selected() };
                let p = self.edit();
                let all = p.tracks.iter_mut().filter(|t| !t.lock).flat_map(|t| &mut t.clips);
                let mut clips: Vec<&mut Clip> = all.filter(|c| ids.contains(&c.id)).collect();
                // when some are off and some are on, all go off first
                let off = clips.iter().any(|c| !c.off);
                clips.iter_mut().for_each(|c| c.off = off);
            }
            Action::AddText => {
                self.add_text(crate::lang::sample("Text"), head);
                self.focus_text = true;
            }
            Action::AddAdjustment => {
                // over what is selected, or from here on
                let sel = self.selected();
                let clips = || sel.iter().filter_map(|id| self.p.clip(*id));
                let span = clips().map(|c| c.start).min().zip(clips().map(|c| c.end()).max());
                self.add_layer(Clip::layer(self.p.fps, &[]), span);
            }
            Action::AddCamera => {
                let what = SPACE_PRESETS.iter().find(|p| p.name == "Camera").expect("it is in the table");
                crate::ui::library::space::put(self, what);
            }
            Action::Stand3D => {
                let sel = crate::ui::inspector::Sel::new(&self.p, &self.selected(), |t, c, _| t.kind == TrackKind::Video && c.can_stand());
                if !sel.ids.is_empty() {
                    let on = sel.clips().any(|c| c.space.is_none());
                    crate::ui::inspector::space::stand(self, &sel, on);
                }
            }
            Action::Play => self.play(if self.rate == 0.0 { 1.0 } else { 0.0 }),
            Action::Stop => self.play(0.0),
            Action::PlayForward => self.play(if self.rate >= 1.0 { (self.rate * 2.0).min(8.0) } else { 1.0 }),
            Action::PlayBack => self.play(if self.rate <= -1.0 { (self.rate * 2.0).max(-8.0) } else { -1.0 }),
            Action::StepBack => self.scrub(head - 1),
            Action::StepForward => self.scrub(head + 1),
            Action::JumpBack => self.scrub(head - second),
            Action::JumpForward => self.scrub(head + second),
            Action::Start => self.seek(0),
            Action::End => self.seek(self.p.duration()),
            Action::PrevCut | Action::NextCut => {
                let clips = self.p.tracks.iter().flat_map(|t| &t.clips).flat_map(|c| [c.start, c.end()]);
                let cuts: BTreeSet<i64> = clips.chain(self.p.marks().into_iter().filter(|m| !m.2.found).map(|m| m.0)).chain([0]).collect();
                let to = if a == Action::PrevCut { cuts.range(..head).next_back() } else { cuts.range(head + 1..).next() };
                if let Some(&t) = to {
                    self.seek(t);
                }
            }
            Action::Marker => {
                let p = self.edit();
                if let Some(i) = p.markers.iter().position(|m| m.t == head) {
                    p.markers.remove(i);
                } else {
                    p.markers.push(Marker { t: head, color: theme::MARKERS[0], ..Default::default() });
                    p.markers.sort_by_key(|m| m.t);
                }
            }
            Action::ClipMarker => {
                // of a picture with its separated sound one is enough
                let ids = self.under_head(head);
                let Some(c) = ids.first().and_then(|id| self.edit().clip_mut(*id)) else { return };
                let t = head - c.start;
                match c.marks.iter().position(|m| m.t == t) {
                    Some(i) => _ = c.marks.remove(i),
                    None => c.marks.push(Marker { t, color: theme::MARKERS[3], ..Default::default() }),
                }
            }
            Action::PrevMarker | Action::NextMarker => {
                let marks = self.p.marks();
                let mut all = marks.iter().map(|m| m.0);
                let to = if a == Action::PrevMarker { all.rfind(|t| *t < head) } else { all.find(|t| *t > head) };
                if let Some(t) = to {
                    self.seek(t);
                }
            }
            Action::RangeIn => {
                let end = self.p.range.map_or(self.p.duration(), |r| r.1);
                self.edit().range = Some((head, end.max(head + 1)));
            }
            Action::RangeOut => {
                let start = self.p.range.map_or(0, |r| r.0);
                self.edit().range = Some((start.min(head), head + 1));
            }
            Action::RangeClear => self.edit().range = None,
            Action::Loop => self.looping = !self.looping,
            Action::ZoomIn => self.zoom(1.4),
            Action::ZoomOut => self.zoom(1.0 / 1.4),
            Action::ZoomFit => self.zoom_fit = true,
            Action::Snap => self.snap = !self.snap,
            Action::CopyCredits => self.copy_credits(),
            Action::ShowPacks => self.show_packs(),
            Action::FillRoom => match self.holes() {
                Ok(h) => self.fill_room(h),
                Err(e) => self.say(e),
            },
            Action::ShowTwice => {
                self.settings.show_twice = !self.settings.show_twice;
                self.save_settings();
            }
            Action::MatchColour => self.match_colour(),
            Action::ShowLost => self.overlay.lost = !self.overlay.lost,
            Action::BeforeAfter => self.overlay.split = !self.overlay.split,
            Action::AroundCut if self.around.is_some() => self.play(0.0),
            Action::AroundCut => self.play_around_cut(),
            Action::JoinCuts => {
                let at = self.selected();
                let places: Vec<_> =
                    at.iter().filter_map(|id| self.p.find(*id)).map(|(t, i)| (t, self.p.tracks[t].clips[i].start)).collect();
                let joined = self.edit().join_needless(&at);
                let now = places.into_iter().filter_map(|(t, at)| self.p.tracks[t].at(at).map(|i| self.p.tracks[t].clips[i].id));
                self.sel = now.collect();
                match joined {
                    0 => self.say("Every cut changes something here"),
                    1 => self.say("1 cut less"),
                    n => self.say(tf!("{n} cuts less")),
                }
            }
            Action::ScrubSound => {
                self.settings.scrub_sound = !self.settings.scrub_sound;
                self.save_settings();
            }
            Action::Magnetic => {
                let p = self.edit();
                p.magnetic = !p.magnetic;
                if !std::mem::replace(&mut self.settings.knows_magnet, true) {
                    self.save_settings();
                }
            }
            Action::Link => {
                let p = self.edit();
                p.linked = !p.linked;
            }
            Action::Ripple => self.ripple = !self.ripple,
            Action::Blade => self.blade = true,
            Action::Select => self.blade = false,
            Action::Fullscreen => self.fullscreen = !self.fullscreen,
            Action::MatchFrame => self.match_frame(),
            Action::MatchBack => self.match_back(),
            Action::SourceInsert => self.source_put(Put::Insert),
            Action::SourceOverwrite => self.source_put(Put::Overwrite),
            Action::SourceEnd => self.source_put(Put::End),
            Action::Record => {
                self.show_panel = Some(Panel::Record);
                self.record_act();
            }
            Action::RecordScreen => {
                let open = self.record.shown();
                self.show_panel = Some(Panel::Record);
                self.film_act(open);
            }
            Action::ShowTones => self.show_panel = Some(Panel::Tones),
            Action::ShowLoudness => self.show_panel = Some(Panel::Loudness),
            Action::ShowScopes => self.show_panel = Some(Panel::Scopes),
            Action::ShowCaptions => self.show_captions(),
            Action::ShowTranscript => self.show_panel = Some(Panel::Transcript),
            Action::Beep => (self.show_panel, self.transcript.beep) = (Some(Panel::Transcript), true),
            Action::Listen => crate::ui::speech::open(self, false),
            Action::ReadAloud => crate::ui::voice::open(self),
            Action::SplitSong => crate::ui::split::open(self),
            Action::ShowPrompter => self.show_panel = Some(Panel::Prompter),
            Action::PrompterRun | Action::PrompterBack | Action::PrompterNext => self.prompter_act(a),
            Action::ShowHistory => self.show_panel = Some(Panel::History),
            Action::MakeMulticam
            | Action::FollowVoices
            | Action::ShowCameras
            | Action::Camera1
            | Action::Camera2
            | Action::Camera3
            | Action::Camera4
            | Action::Camera5
            | Action::Camera6
            | Action::Camera7
            | Action::Camera8
            | Action::Camera9 => self.multicam_act(a),
            Action::SyncSound
            | Action::FindBeats
            | Action::TapBeat
            | Action::FindAlike
            | Action::CutMarkers
            | Action::PlaceMarkers
            | Action::BeatsHalf
            | Action::BeatsDouble
            | Action::BeatsShift
            | Action::BeatsClear
            | Action::CutBeats
            | Action::CutBeats2
            | Action::CutBeats4
            | Action::PlaceBeats
            | Action::PlaceBeats2
            | Action::PlaceBeats4
            | Action::FitMusic => self.music_act(a),
        }
    }

    /// Would this do anything now? For menus, a line that does nothing is grey. The key always works, some of them say what is missing.
    pub fn can(&self, a: Action) -> bool {
        let sel = || self.selected();
        let line = |id: &Id| self.p.clip(*id).and_then(|c| self.p.media_of(c)).filter(|m| m.is_line()).map(|m| m.id);
        match a {
            Action::Cut
            | Action::Copy
            | Action::SelectSameFile
            | Action::SelectSameColor
            | Action::SelectSameEffect
            | Action::Duplicate
            | Action::Delete
            | Action::RippleDelete
            | Action::Stand3D
            | Action::BehindPeople
            | Action::MakeDefault
            | Action::MakeCompound => !self.sel.is_empty(),
            Action::KeepInLibrary => crate::ui::library::yours::can_keep(self),
            Action::PutTakes | Action::NextTake | Action::PrevTake | Action::SpreadTakes => self.can_take(a),
            Action::Paste => self.clipboard.is_some() || !self.keys.clipboard.is_empty() || self.something_elsewhere(),
            Action::PasteSettings => self.clipboard.is_some() && !self.sel.is_empty(),
            Action::Lift | Action::Extract => self.p.range.is_some(),
            Action::Group => sel().len() > 1,
            Action::Ungroup => sel().iter().any(|id| self.p.clip(*id).is_some_and(|c| c.group.is_some())),
            Action::OpenCompound | Action::TakeApart => sel().iter().any(|id| line(id).is_some()),
            Action::LeaveTimeline => self.way().len() > 1,
            Action::Bake => sel().iter().any(|id| self.p.clip(*id).is_some_and(|c| self.p.media_of(c).is_none_or(|m| m.baked.is_none()))),
            Action::Unbake => sel().iter().any(|id| self.p.clip(*id).and_then(|c| self.p.media_of(c)?.baked).is_some()),
            Action::MakeIndependent => sel().iter().filter_map(line).any(|m| self.p.uses(m) > 1),
            Action::Split
            | Action::SplitScenes
            | Action::Freeze
            | Action::OnOff
            | Action::Crop
            | Action::Track
            | Action::TrackSurface
            | Action::TrackBlur
            | Action::CutOut
            | Action::Rename
            | Action::DetachAudio
            | Action::CloseGaps
            | Action::JoinCuts
            | Action::MatchColour
            | Action::AroundCut
            | Action::HideJump
            | Action::CloseAllGaps => self.p.tracks.iter().any(|t| !t.clips.is_empty()),
            _ => true,
        }
    }

    fn selectable(&self) -> impl Iterator<Item = &Clip> {
        self.p.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips)
    }

    /// Match any value in the original selection. A match never brings in further effects of its own.
    fn select_same(&mut self, a: Action) {
        let selected = || self.selectable().filter(|c| self.sel.contains(&c.id));
        self.sel = match a {
            Action::SelectSameFile => {
                // Two entries in the library can point at the same file. Timelines only have a stand-in path.
                let files = self.p.media.iter().filter(|m| !m.is_line() && !m.path.as_os_str().is_empty());
                let paths: BTreeMap<_, _> = files.map(|m| (m.id, &m.path)).collect();
                let file = |c: &Clip| paths.get(&c.media()?).copied();
                let same: BTreeSet<_> = selected().filter_map(file).collect();
                if same.is_empty() {
                    return self.say("Select a clip from a file first");
                }
                self.selectable().filter(|c| file(c).is_some_and(|p| same.contains(p))).map(|c| c.id).collect()
            }
            Action::SelectSameColor => {
                let colors: BTreeSet<_> = selected().filter_map(|c| c.color).collect();
                if colors.is_empty() {
                    return self.say("Select a clip with a colour on the timeline first");
                }
                self.selectable().filter(|c| c.color.is_some_and(|v| colors.contains(&v))).map(|c| c.id).collect()
            }
            Action::SelectSameEffect => {
                let picture: BTreeSet<_> = selected().flat_map(|c| &c.effects).map(|e| &e.kind).filter(|k| !k.is_empty()).collect();
                let sound: BTreeSet<_> = selected().flat_map(|c| &c.sound_effects).map(|e| e.fx.name()).collect();
                if picture.is_empty() && sound.is_empty() {
                    return self.say("Select a clip with an effect first");
                }
                let matches = |c: &&Clip| {
                    c.effects.iter().any(|e| picture.contains(&e.kind)) || c.sound_effects.iter().any(|e| sound.contains(e.fx.name()))
                };
                self.selectable().filter(matches).map(|c| c.id).collect()
            }
            _ => return,
        };
    }

    /// The selected clips under the playhead. With none selected the main clip there and what is grouped
    /// to it, so music and titles are left alone, and only without one of those everything.
    pub(in crate::ui) fn under_head(&self, head: i64) -> Vec<Id> {
        let here = |c: &&Clip| c.start <= head && head < c.end();
        let all: BTreeSet<Id> = self.p.tracks.iter().filter(|t| !t.lock).flat_map(|t| &t.clips).filter(here).map(|c| c.id).collect();
        let main = self.p.of_kind(TrackKind::Video).first().and_then(|&t| Some(self.p.tracks[t].clips[self.p.tracks[t].at(head)?].id));
        let main = self.p.with_groups(&main.into_iter().collect());
        for some in [self.selected(), main] {
            if !some.is_disjoint(&all) {
                return all.intersection(&some).copied().collect();
            }
        }
        all.into_iter().collect()
    }

    pub(in crate::ui) fn copy(&mut self) {
        let sel = self.selected();
        if sel.is_empty() {
            return;
        }
        self.keys.clipboard.clear();
        self.clipboard = Some((self.p.clone(), sel));
        self.ctx.copy_text(crate::ui::paste::mark());
    }

    pub(in crate::ui) fn add_text(&mut self, text: String, at: i64) {
        let len = self.p.fps.f64().round() as i64 * 3;
        let p = self.edit();
        let id = p.id();
        p.place_above(Clip::new(id, Kind::Text(TextStyle { text, ..Default::default() }), at, len));
        self.sel = [id].into();
        self.dress_new();
    }

    /// Put the copied clips at `at`, on their old tracks when there is room. They can come from another project.
    pub(in crate::ui) fn paste(&mut self, at: i64) {
        let Some((from, ids)) = self.clipboard.clone() else { return };
        let mut from = (*from).clone();
        if from.fps != self.p.fps {
            from.set_fps(self.p.fps);
        }
        let clips = || from.tracks.iter().enumerate().flat_map(|(t, tr)| tr.clips.iter().map(move |c| (t, tr.kind, c)));
        let mut clips: Vec<_> = clips().filter(|c| ids.contains(&c.2.id)).collect();
        // backgrounds last: a new track for them moves all others up by one
        clips.sort_by_key(|c| from.tracks[c.0].under);
        let Some(first) = clips.iter().map(|c| c.2.start).min() else { return };
        let mut new = BTreeSet::new();
        let mut groups = std::collections::BTreeMap::new();
        let (mut copies, mut known) = (vec![], Default::default());
        let rows: Vec<usize> = clips.iter().map(|c| c.0).filter(|t| !from.tracks[*t].under).collect();
        for (t, kind, old) in clips {
            let p = self.edit();
            let Some(mut c) = p.bring(&from, old, &mut known) else { continue };
            if let Some(why) = p.media_of(&c).map(|m| m.id).and_then(|m| p.refuses(m)) {
                self.say(tf!("Not pasted: {}", why.to_lowercase()));
                continue;
            }
            let p = self.edit();
            c.id = p.id();
            copies.push((old.id, c.id));
            c.start += at - first;
            c.group = c.group.map(|g| *groups.entry(g).or_insert_with(|| p.id()));
            new.insert(c.id);
            let to = if from.tracks[t].under { t } else { p.goal_of_copy(&from, &rows, t).unwrap_or(t) };
            if p.tracks
                .get(to)
                .is_some_and(|o| o.kind == kind && !o.lock && o.captions <= from.tracks[t].captions && o.free(c.start, c.end()))
            {
                p.tracks[to].clips.push(c);
                p.tracks[to].sort();
            } else if from.tracks[t].under {
                p.place_under(c);
            } else {
                p.place(kind, c);
            }
        }
        self.edit().settle_copies(&copies);
        self.sel = new;
    }
}
