//! Keyboard use and visibility: a focus ring on every control, Esc to close a window, and an
//! optional high contrast color set.

use crate::gui::asm_gtk::*;
use crate::gui::gtk_ffi::*;
use crate::gui::win95_theme::Win95Window;
use crate::gui::NativeGuiApp;
use std::cell::Cell;

/// Above the theme (800) and the zoom style.
const PRIORITY: u32 = 900;
const KEY_ESCAPE: u32 = 0xFF1B;

/// The dotted ring of Windows 95 inside the control that has the keyboard.
const FOCUS_CSS: &str = "
button:focus, checkbutton:focus, combobox:focus, combobox button:focus, scale:focus, treeview.view:focus, radiobutton:focus {
    outline: 1px dotted #000000;
    outline-offset: -4px;
}
treeview.view:focus { outline-offset: -1px; }
entry:focus { outline: 1px dotted #000000; outline-offset: -2px; }
row:selected:focus { outline: 1px dotted #FFFFFF; outline-offset: -2px; }
.win95-ctrl-btn:focus { outline-offset: -3px; }
";

const CONTRAST_CSS: &str = "
* { color: #000000; text-shadow: none; }
window, .background, .win95-outer, .win95-toolbar, .win95-taskbar, .win95-status, menubar, menu, frame, popover, .dialog-vbox,
.win95-gutter, .win95-gutter text, .win95-gutter-wrap, scrollbar trough, scrolledwindow junction, textview, textview text, entry {
    background-color: #FFFFFF;
    background-image: none;
}
button, entry, .win95-sunken, menu, popover, checkbutton check { border: 2px solid #000000; box-shadow: none; }
button, scrollbar button { background-color: #FFFFFF; background-image: none; }
button:hover, menubar > menuitem:hover, menu > menuitem:hover, menubar > menuitem:hover *, menu > menuitem:hover * {
    background-color: #000000;
    color: #FFFFFF;
}
button:hover label { color: #FFFFFF; background-color: transparent; }
button:disabled, button:disabled label { color: #595959; }
.win95-titlebar, .win95-titlebar label { background-color: #000000; color: #FFFFFF; }
scrollbar slider { background-color: #000000; }
textview text selection, entry selection, treeview.view:selected, row:selected, row:selected label {
    background-color: #000000;
    color: #FFFFFF;
}
button:focus, entry:focus, checkbutton:focus, combobox button:focus { outline: 2px solid #0000FF; outline-offset: -5px; }
";

thread_local! {
    static CONTRAST: Cell<bool> = const { Cell::new(false) };
    static PROVIDER: Cell<*mut GtkCssProvider> = const { Cell::new(std::ptr::null_mut()) };
}

pub fn contrast_on() -> bool {
    CONTRAST.with(|c| c.get())
}

pub unsafe fn init(app: &NativeGuiApp) {
    let provider = gtk_css_provider_new();
    gtk_style_context_add_provider_for_screen(gdk_screen_get_default(), provider, PRIORITY);
    PROVIDER.with(|p| p.set(provider));
    load_css(false);
    for w in app.all_windows().into_iter().skip(1) {
        close_with_escape(w);
    }
}

/// Runs after the window's own handlers, so a search box may use Esc itself.
pub unsafe fn close_with_escape(w: &Win95Window) {
    on_key(w.window, on_window_key);
}

unsafe extern "C" fn on_window_key(w: *mut GtkWidget, ev: *mut GdkEventKey, _data: gpointer) -> gboolean {
    if (*ev).keyval != KEY_ESCAPE {
        return GFALSE;
    }
    // By identity: the window must also leave the taskbar strip.
    let mut win = None;
    crate::gui::with_app(|a| win = a.all_windows().into_iter().find(|x| x.window == w).cloned());
    match win {
        Some(win) => {
            win.hide();
            crate::gui::with_app(|a| a.refresh_taskbar());
            GTRUE
        }
        None => GFALSE,
    }
}

pub unsafe fn set_contrast(on: bool) {
    if contrast_on() != on {
        CONTRAST.with(|c| c.set(on));
        load_css(on);
    }
}

unsafe fn load_css(contrast: bool) {
    let css = if contrast { format!("{FOCUS_CSS}{CONTRAST_CSS}") } else { FOCUS_CSS.to_string() };
    let provider = PROVIDER.with(|p| p.get());
    gtk_css_provider_load_from_data(provider, css.as_ptr() as _, css.len() as _, std::ptr::null_mut());
}

/// Puts the keyboard on the first menu, like Alt in Windows 95.
pub unsafe fn focus_menu_bar(app: &NativeGuiApp) -> Option<*mut GtkWidget> {
    let kids = gtk_container_get_children(app.main_win.win.content_box);
    let first = if kids.is_null() { None } else { Some((*kids).data as *mut GtkWidget) };
    g_list_free(kids);
    first
}
