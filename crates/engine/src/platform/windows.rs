//! Windows implementation of the platform API.

use std::os::windows::fs::MetadataExt;

const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;

pub fn is_hidden(md: &std::fs::Metadata) -> bool {
    md.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
}
