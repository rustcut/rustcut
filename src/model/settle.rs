use crate::model::*;

impl Project {
    /// Puts in order what a step since `base` has left behind, whoever made it: gaps on the main track, clips that go along with
    /// it, tracks that became empty. `orphans` is `Renderer::orphans`, for clips that followed one that is gone.
    pub fn settle(&mut self, base: &Project, drop_empty: bool, orphans: impl FnOnce(&Project, &mut Project)) {
        self.tracks.iter_mut().flat_map(|t| &mut t.clips).for_each(|c| {
            c.tidy_text();
            c.tidy_drives();
        });
        self.keep_a_main();
        self.pack_main();
        self.follow_main(base);
        self.keep_cuts(base);
        orphans(base, self);
        if drop_empty {
            self.drop_emptied(base);
        }
        self.settle_lines();
    }
}
