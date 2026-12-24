//! Drawing text for the terminal.
//!
//! The board and the alert lists are built from [`Text`]: lines of styled
//! [`Span`]s, measured in terminal columns. They are plain values, so layout is
//! tested without a terminal; [`Text::render`] turns a line into a string, with or
//! without ANSI colors as the caller's [`ColorMode`] says ([`term`](crate::term)
//! decides it for each stream), and the caller decides where to write it.
//!
//! Routes are drawn as [badges](badge) in their official colors, and alert text is
//! [wrapped](wrap()) to the terminal's width without ever splitting a badge. Besides
//! the board and the alert lists, [`TripView`] draws one train on its track, for `subway
//! follow`.

mod alerts;
mod badge;
mod board;
mod color;
mod styled;
mod track;
mod trip;
mod wrap;

pub use alerts::{BOARD_ALERT_LINES, alert_details, alert_line, alert_list, upcoming_list};
pub use anstyle::Style;
pub use badge::{badge, is_known_route, route_text};
pub use board::{Board, SIDE_BY_SIDE_WIDTH, Section, draw_boards};
pub use color::ColorMode;
pub use styled::{Span, Text, display_width};
pub(crate) use styled::{is_unsafe, terminal_safe};
pub use trip::{FollowCommand, NextTrain, TripView, late_known_until};
pub use wrap::{hang, wrap, wrap_hanging};
pub(crate) use wrap::{widest_part, widest_word};
