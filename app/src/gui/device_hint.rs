//! Line under the editor that offers the windows of the virtual devices a program talks to.
//! It appears after compiling and goes away once the windows are open.

use crate::devices::VirtualDeviceId;
use crate::gui::device_windows::DeviceWindows;
use crate::gui::gtk_ffi::*;
use crate::gui::{detect_context_windows, with_app_mut};

pub struct DeviceHint {
    bar: *mut GtkWidget,
    label: *mut GtkWidget,
    /// Devices the program uses, until the user dismisses the line.
    devices: Vec<VirtualDeviceId>,
}

fn name(id: VirtualDeviceId) -> &'static str {
    match id {
        VirtualDeviceId::LedDisplay => "LED Display",
        VirtualDeviceId::TrafficLights => "Traffic Lights",
        VirtualDeviceId::StepperMotor => "Stepper Motor",
        VirtualDeviceId::Thermometer => "Thermometer",
        VirtualDeviceId::Robot => "Robot",
        VirtualDeviceId::Printer => "Printer",
        VirtualDeviceId::Simple => "Simple I/O (Port 110/112)",
        VirtualDeviceId::VgaState => "VGA",
    }
}

impl DeviceHint {
    pub unsafe fn new(parent: *mut GtkWidget) -> Self {
        let bar = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 4);
        add_class(bar, "win95-notice");
        let label = new_label("");
        gtk_label_set_xalign(label, 0.0);
        gtk_box_pack_start(bar, label, GTRUE, GTRUE, 4);
        for (text, f) in [("Open Window", on_open as Click), ("Dismiss", on_dismiss)] {
            let b = new_button(text);
            connect_signal(b, "clicked", std::mem::transmute::<Click, GCallback>(f), std::ptr::null_mut());
            gtk_box_pack_start(bar, b, GFALSE, GFALSE, 0);
        }
        gtk_box_pack_start(parent, bar, GFALSE, GFALSE, 0);
        gtk_widget_show_all(bar);
        gtk_widget_hide(bar);
        // Showing the main window must not bring the line up.
        crate::gui::asm_gtk::gtk_widget_set_no_show_all(bar, GTRUE);
        Self { bar, label, devices: Vec::new() }
    }

    pub fn program_loaded(&mut self, src: &str) {
        self.devices = detect_context_windows(src).devices;
        // The emulator screen shows graphics; that window is only for the VGA registers.
        self.devices.retain(|d| *d != VirtualDeviceId::VgaState);
    }

    pub unsafe fn dismiss(&mut self) {
        self.devices.clear();
        gtk_widget_hide(self.bar);
    }

    /// Devices whose window is still closed.
    unsafe fn closed(&self, wins: &DeviceWindows) -> Vec<VirtualDeviceId> {
        self.devices.iter().copied().filter(|d| !wins.is_device_visible(*d)).collect()
    }

    pub unsafe fn refresh(&mut self, wins: &DeviceWindows, zen: bool) {
        // A window that was open and is closed again was closed on purpose.
        self.devices = self.closed(wins);
        if self.devices.is_empty() || zen {
            gtk_widget_hide(self.bar);
            return;
        }
        let names: Vec<_> = self.devices.iter().map(|d| crate::i18n::t(name(*d))).collect();
        set_label_text(self.label, &crate::i18n::tf("This program uses a virtual device: {}", &[&names.join(", ")]));
        gtk_widget_show(self.bar);
    }

    pub unsafe fn is_shown(&self) -> bool {
        gtk_widget_get_visible(self.bar) != 0
    }
}

type Click = unsafe extern "C" fn(*mut GtkWidget, gpointer);

pub(crate) unsafe extern "C" fn on_open(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        let devices = app.debug_ext.device_hint().map(|h| h.devices.clone()).unwrap_or_default();
        for d in devices {
            app.devices.activate(d, &mut app.cpu.port_bus);
            app.dev_wins.open_device(d);
        }
        app.refresh_all();
    });
}

unsafe extern "C" fn on_dismiss(_w: *mut GtkWidget, _d: gpointer) {
    with_app_mut(|app| {
        if let Some(h) = app.debug_ext.device_hint() {
            h.dismiss();
        }
    });
}
