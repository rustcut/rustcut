//! The test plugins of rustcut as a file, for a real 32 bit program on a real Windows.
#![allow(dead_code)]
mod audio {
    pub const CHUNK: usize = 256;
}
#[path = "../../src/plugins/test_vst2.rs"]
mod test_vst2;
#[path = "../../src/plugins/vst2_api.rs"]
mod vst2_api;

#[unsafe(no_mangle)]
pub extern "C" fn VSTPluginMain(host: vst2_api::Ask) -> *mut vst2_api::Effect {
    test_vst2::shell(host)
}
