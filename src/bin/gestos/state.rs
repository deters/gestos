use crate::extension::ExtensionStatus;
use gestos::config::{ActionType, Configuration};
use gtk4 as gtk;
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct EditorActionOption {
    pub category: usize,
    pub action_type: ActionType,
    pub name: String,
    pub tooltip: String,
}

pub struct AppState {
    /// Short-lived notices, such as one to undo a deletion.
    pub toasts: adw::ToastOverlay,
    pub config: Configuration,
    pub main_list: gtk::ListBox,
    /// The gestures by the app they're for, each under its heading, in place of the list when
    /// they're for more than one.
    pub gesture_groups: gtk::Box,
    pub search_entry: gtk::SearchEntry,
    pub window: gtk::ApplicationWindow,
    pub newly_added_gestures: Vec<String>,
    /// The gesture to show once the search is cleared, as one just made from a search.
    pub show_after_search: Option<String>,
    pub dbus_conn: Option<zbus::blocking::Connection>,
    pub empty_state_box: adw::StatusPage,
    /// The arrows "Your Gestures" shows while there are none, pointing to the sidebar.
    pub empty_arrows: gtk::DrawingArea,
    /// Over the whole window, where the tour shows.
    pub tour_host: gtk::Overlay,
    pub action_options: Vec<EditorActionOption>,
    /// Action templates offered only for some apps, on their pages.
    pub app_templates: Vec<crate::action_templates::ActionTemplate>,
    pub visible_suggestions: Vec<crate::suggestions::Suggestion>,
    /// What a category offers apart, before its own: the one to make its own of.
    pub apart_list: gtk::ListBox,
    pub visible_apart: Vec<EditorActionOption>,
    pub suggestion_box: gtk::Box,
    pub suggestion_no_match: gtk::Label,
    pub suggestion_list: gtk::ListBox,
    /// Whether the GNOME extension can run the actions that need it.
    pub extension_status: ExtensionStatus,
    /// Says when the extension running is older than this Gestos, and what updates it.
    pub extension_banner: crate::ui::main_window::ExtensionBanner,
    /// The category of actions open, on a page of its own in place of the gestures.
    pub open_category: Option<crate::suggestions::Category>,
    pub category_page: Option<crate::ui::main_window::CategoryPage>,
    /// An app's own shortcuts, on a page of their own, while open.
    pub app_page: Option<crate::ui::main_window::AppPage>,
    /// The page of every gesture, and a category's or an app's page in its place.
    pub pages: gtk::Stack,
    /// In the content's header while there's a page to go back to: an app's page's category, or
    /// the sidebar while it and the page take turns.
    pub back_button: gtk::Button,
    /// The sidebar and the page it picks, side by side, or in turns in a narrow window.
    pub leaflet: adw::Leaflet,
    /// The name of the page shown, in the content's header.
    pub content_title: adw::WindowTitle,
    /// The page of every gesture, then the categories.
    pub sidebar: gtk::ListBox,
    /// What each row of the sidebar opens, None for the page of every gesture, and its count.
    pub sidebar_rows: Vec<(Option<crate::suggestions::Category>, gtk::Label)>,
    /// The setup page open, like Settings, after the categories in the sidebar, and its page.
    pub setup_page: Option<(crate::ui::main_window::SetupPage, gtk::Widget)>,
    /// The page the window was showing when it was last closed, by name, to open once it's
    /// listed.
    pub restore_page: Option<String>,
}
