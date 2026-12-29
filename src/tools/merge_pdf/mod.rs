//! Joins PDFs into one without flattening them: page contents are copied as they are.

mod attributes;
mod damage;
mod files;
mod forms;
mod layers;
mod links;
mod merge;
mod objects;
mod outlines;
mod output;
mod previews;
mod render;
mod source;
mod ui;

pub use merge::{IfTaken, MergeError, MergeReport, merge_files};
pub use ui::MergePdfTool;
