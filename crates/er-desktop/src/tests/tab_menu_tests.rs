use er_service::front_end::TabKey;

use super::tab_resource_tests::{send_on_a_thread, state, two_tabs, with_storage};
use crate::state::DesktopState;
use crate::tab_menu::{run, TabMenuAction};

fn pick(state: &DesktopState, action: TabMenuAction) {
    run(state, action, &|command| {
        send_on_a_thread(state, command, None).map(|_| ())
    });
}

fn active(state: &DesktopState) -> Option<TabKey> {
    state.service.registry().tabs_view().active
}

fn open_keys(state: &DesktopState) -> Vec<TabKey> {
    let view = state.service.registry().tabs_view();
    view.tabs.iter().map(|tab| tab.key).collect()
}

#[test]
fn next_and_previous_tab_wrap_through_the_service() {
    with_storage(|dir| {
        let state = state(dir);
        let (first, second) = two_tabs(&state, dir);

        pick(&state, TabMenuAction::NextTab);
        assert_eq!(active(&state), Some(first));
        pick(&state, TabMenuAction::NextTab);
        assert_eq!(active(&state), Some(second));
        pick(&state, TabMenuAction::PreviousTab);
        assert_eq!(active(&state), Some(first));
        pick(&state, TabMenuAction::PreviousTab);
        assert_eq!(active(&state), Some(second));
        assert_eq!(open_keys(&state), vec![first, second]);
    });
}

#[test]
fn close_tab_closes_the_active_tab_once_and_keeps_the_last() {
    with_storage(|dir| {
        let state = state(dir);
        let (first, _) = two_tabs(&state, dir);

        pick(&state, TabMenuAction::CloseTab);
        assert_eq!(open_keys(&state), vec![first]);
        assert_eq!(active(&state), Some(first));

        pick(&state, TabMenuAction::CloseTab);
        assert_eq!(open_keys(&state), vec![first]);
        assert_eq!(active(&state), Some(first));
    });
}

#[test]
fn close_window_never_reaches_the_tab_list() {
    with_storage(|dir| {
        let state = state(dir);
        let (first, second) = two_tabs(&state, dir);
        run(&state, TabMenuAction::CloseWindow, &|command| {
            panic!("close window sent {command:?}")
        });
        assert_eq!(open_keys(&state), vec![first, second]);
    });
}
