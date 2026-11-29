//! Tests of the indentation a format is asked with (ADR 0192, step 5).
//!
//! Must not depend on: the window system or the servers' threads.

use oso_core::indent::{Settings, Style};
use oso_lsp::server::AskContext;

use super::options_of;

#[test]
fn spaces_send_a_levels_columns_and_tabs_a_tabs_width() {
    let spaces = Settings::new(2, Style::Spaces, 8).unwrap();
    assert_eq!(
        options_of(spaces),
        AskContext::Format {
            tab_size: 2,
            spaces: true
        }
    );
    let tabs = Settings::new(4, Style::Tabs, 8).unwrap();
    assert_eq!(
        options_of(tabs),
        AskContext::Format {
            tab_size: 8,
            spaces: false
        }
    );
}
