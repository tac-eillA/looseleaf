//! GPUI canvas, rendering, tablet input and shared desktop controls.

use looseleaf_domain::{gesture, graph};
use looseleaf_runtime::{execution, lifecycle, reading};
use looseleaf_storage::{canvases, store};
pub mod ui;
gpui::actions!(looseleaf, [EscapeShortcut]);
pub mod capture;
pub mod design;
pub mod editor;
pub mod icons;
pub mod rail;
pub mod skin;
pub mod tablet;
