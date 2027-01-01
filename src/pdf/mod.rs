//! Reading, changing and saving PDFs. Nothing here needs a window.

mod assemble;
pub(crate) mod attributes;
mod damage;
mod error;
pub(crate) mod form_fields;
pub(crate) mod jpeg;
mod links;
pub(crate) mod merger;
pub(crate) mod objects;
pub(crate) mod output;
pub(crate) mod pictures;
mod progress;
pub(crate) mod prune;
pub(crate) mod render;
mod save;
pub(crate) mod source;
mod take;
pub(crate) mod trim;
pub(crate) mod workers;

pub use assemble::{Assembled, Part, assemble, assemble_every};
pub use error::PdfError;
pub use progress::Progress;
pub use save::IfTaken;
pub(crate) use save::{check_output_is_not_an_input, save_file, save_folder, save_pdf};
pub use take::{PageChoice, Turn};
pub(crate) use take::{Taker, may_hold_more_warning};
