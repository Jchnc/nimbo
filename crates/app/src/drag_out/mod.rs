//! Dragging entries out of the window into Explorer or the desktop: what is
//! offered to the drop target and where its bytes come from.
//!
//! [`plan`] resolves the picked entries (and the contents of folders) into
//! the list the target is told about; [`DriveDrag`] serves that list to the
//! native drag of `nimbo-platform`, fetching each file from Drive as the
//! target reads it, so nothing is staged on disk.

mod plan;
mod provider;
mod reader;

pub use plan::{Lister, PlanError, plan};
pub use provider::{DriveDrag, PlanSlot, Report};
