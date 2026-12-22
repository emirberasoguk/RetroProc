//! 100% Pure Native Rust Win32/Win95 Multi-Window GUI Engine (GTK3 + GDK3 + Cairo FFI)
//! ZERO WebKit, ZERO HTML/CSS/JS, ZERO HTTP server.

pub mod asm_access;
pub mod asm_edit;
pub mod asm_ext;
pub mod asm_gtk;
pub mod asm_gutter;
pub mod asm_views;
pub mod aux_windows;
pub mod cp437_font;
pub mod customize;
pub mod debug_ext;
pub mod debug_list;
pub mod device_hint;
pub mod device_windows;
pub mod disk_watch;
pub mod edit_ext;
pub mod edit_gtk;
pub mod edit_keys;
pub mod edit_options;
pub mod editor_ops;
pub mod ext;
pub mod frm_emulation;
pub mod frm_main;
pub mod frm_screen;
pub mod gtk_ffi;
pub mod help_tr;
pub mod help_window;
pub mod projects;
pub mod session;
pub mod smoke;
pub mod history_window;
pub mod nav_actions;
pub mod nav_complete;
pub mod nav_ext;
pub mod nav_gtk;
pub mod nav_gutter;
pub mod nav_list;
pub mod nav_lsp;
pub mod nav_panels;
pub mod nav_rename;
pub mod nav_search;
pub mod tool_windows;
pub mod tutorial;
pub mod vars_model;
pub mod welcome;
pub mod win95_dialogs;
pub mod win95_theme;

use crate::assembler::assemble;
use crate::cpu::breakpoints::{Goal, Stop};
use crate::cpu::Cpu8086;
use crate::devices::{parse_start_directives, DeviceManager, VirtualDeviceId};
use crate::gui::aux_windows::AuxWindows;
use crate::gui::device_windows::DeviceWindows;
use crate::gui::frm_emulation::EmulationWindow;
use crate::gui::frm_main::MainWindow;
use crate::gui::frm_screen::ScreenWindow;
use crate::gui::gtk_ffi::*;
use crate::gui::help_window::HelpWindow;
use crate::gui::history_window::HistoryWindow;
use crate::gui::tool_windows::ToolWindows;
use crate::gui::win95_theme::{install_win95_theme, Win95Window};
use crate::types::{AssemblerResult, StepResult};
use std::cell::RefCell;
use std::path::Path;
use std::time::{Duration, Instant};

/// A program at full speed runs in slices of this length; the rest of the timer's interval is
/// for drawing and input, so that it can be paused.
const SLICE: Duration = Duration::from_millis(12);
const SLICE_INTERVAL_MS: u32 = 20;
/// The first slice runs before anything is drawn; most programs end in it.
const FIRST_SLICE: Duration = Duration::from_millis(60);
const REFRESH_INTERVAL: Duration = Duration::from_millis(60);

thread_local! {
    static APP: RefCell<Option<NativeGuiApp>> = RefCell::new(None);
}

pub fn with_app<F: FnOnce(&NativeGuiApp)>(f: F) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        APP.with(|cell| {
            if let Ok(borrow) = cell.try_borrow() {
                if let Some(app) = borrow.as_ref() {
                    f(app);
                }
            }
        });
    }));
}

pub fn with_app_mut<F: FnOnce(&mut NativeGuiApp)>(f: F) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        APP.with(|cell| {
            if let Ok(mut borrow) = cell.try_borrow_mut() {
                if let Some(app) = borrow.as_mut() {
                    f(app);
                }
            }
        });
    }));
}

pub struct NativeGuiApp {
    pub cpu: Cpu8086,
    pub devices: DeviceManager,
    pub last_asm: Option<AssemblerResult>,
    pub last_source: String,
    pub config: crate::platform::AppConfig,
    pub current_file: Option<String>,
    pub running: bool,
    pub resume_after_key: bool,
    /// What the running program runs towards.
    pub goal: Goal,
    /// The goal of a run that stopped to wait for a key.
    pub pending_goal: Option<Goal>,
    last_refresh: Instant,
    pub step_delay_ms: u32,
    pub run_timer_id: Option<u32>,
    pub highlight_timer_id: Option<u32>,
    /// Source line marked as executing in the main editor (1-based).
    pub editor_exec_line: std::cell::Cell<Option<usize>>,

    pub main_win: MainWindow,
    pub emu_win: EmulationWindow,
    pub screen_win: ScreenWindow,
    pub aux: AuxWindows,
    pub tools: ToolWindows,
    pub help_win: HelpWindow,
    pub history_win: HistoryWindow,
    pub dev_wins: DeviceWindows,

    pub edit_ext: edit_ext::State,
    pub nav_ext: nav_ext::State,
    pub debug_ext: debug_ext::State,
    pub asm_ext: asm_ext::State,
    pub welcome: Option<welcome::Welcome>,
    pub customize: Option<customize::Customize>,
    pub tutorial: tutorial::State,
}

impl NativeGuiApp {
    pub unsafe fn new() -> Self {
        let config = crate::platform::AppConfig::load();
        crate::i18n::set_lang(crate::i18n::resolve_from_env(&config.language));
        // GTK picks its own texts (file chooser, context menus) by this, where its catalogue is installed.
        std::env::set_var("LANGUAGE", crate::i18n::code(crate::i18n::lang()));
        let main_win = MainWindow::new(on_window_state_changed);
        let emu_win = EmulationWindow::new(on_window_state_changed, &config.cli_args);
        let screen_win = ScreenWindow::new(on_window_state_changed);
        let aux = AuxWindows::new(on_window_state_changed);
        let tools = ToolWindows::new(on_window_state_changed);
        let help_win = HelpWindow::new(on_window_state_changed);
        let history_win = HistoryWindow::new(on_window_state_changed);
        let dev_wins = DeviceWindows::new(on_window_state_changed);

        let mut cpu = Cpu8086::new();
        let floppy_path = crate::platform::floppy_image_path();
        if floppy_path.is_file() {
            let _ = cpu.floppy.load_from_file(&floppy_path);
        }

        Self {
            cpu,
            devices: DeviceManager::new(),
            last_asm: None,
            last_source: String::new(),
            config,
            current_file: None,
            running: false,
            resume_after_key: false,
            goal: Goal::Continue,
            pending_goal: None,
            last_refresh: Instant::now(),
            step_delay_ms: 0,
            run_timer_id: None,
            highlight_timer_id: None,
            editor_exec_line: std::cell::Cell::new(None),
            main_win,
            emu_win,
            screen_win,
            aux,
            tools,
            help_win,
            history_win,
            dev_wins,
            edit_ext: Default::default(),
            nav_ext: Default::default(),
            debug_ext: Default::default(),
            asm_ext: Default::default(),
            welcome: None,
            customize: None,
            tutorial: Default::default(),
        }
    }

    pub unsafe fn all_windows(&self) -> Vec<&Win95Window> {
        let mut wins = vec![
            &self.main_win.win,
            &self.emu_win.win,
            &self.screen_win.win,
            &self.help_win.win,
            &self.history_win.win,
            &self.aux.flags_win,
            &self.aux.flag_analyzer_win,
            &self.aux.alu_win,
            &self.aux.fpu_win,
            &self.aux.stack_win,
            &self.aux.vars_win,
            &self.aux.mem_win,
            &self.aux.ext_win,
            &self.aux.orig_win,
            &self.aux.sym_win,
            &self.aux.list_win,
            &self.aux.debug_win,
            &self.aux.cond_win,
            &self.aux.dta_win,
            &self.main_win.find_win,
            &self.emu_win.cli_win,
            &self.tools.evaluator,
            &self.tools.convertor,
            &self.tools.ascii_win,
            &self.tools.options_win,
            &self.tools.about_win,
            &self.dev_wins.led_win,
            &self.dev_wins.traffic_win,
            &self.dev_wins.stepper_win,
            &self.dev_wins.thermo_win,
            &self.dev_wins.robot_win,
            &self.dev_wins.printer_win,
            &self.dev_wins.simple_win,
            &self.dev_wins.vga_win,
        ];
        wins.extend(ext::windows(self));
        wins
    }

    /// Windows on the screen, without the minimised ones.
    pub fn all_windows_shown(&self) -> Vec<&Win95Window> {
        let shown = |w: &&Win95Window| unsafe { w.is_visible() } && !w.is_minimized();
        unsafe { self.all_windows() }.into_iter().filter(shown).collect()
    }

    pub unsafe fn present_window_by_index(&self, idx: usize) {
        let wins = self.all_windows();
        if let Some(w) = wins.get(idx) {
            w.present();
        }
    }

    pub unsafe fn refresh_taskbar(&self) {
        let wins = self.all_windows();
        self.main_win.rebuild_taskbar(&wins);
    }

    pub unsafe fn compile_current(&mut self, open_emulator: bool) {
        self.stop_running();
        let src = get_text_view_text(self.main_win.editor_tv);
        self.last_source = src.clone();
        let res = assemble(&src);

        let mut out = String::new();
        for err in &res.errors {
            out.push_str(&format!(
                "Line {}: [{}] {}\n",
                err.line, err.severity, err.message
            ));
        }

        if res.ok {
            out.push_str(&format!(
                "Compiled OK ({} bytes, format: {}, load: {:04X}:{:04X})\n",
                res.binary.len(),
                res.format.as_str().to_uppercase(),
                res.load_segment,
                res.load_offset
            ));
            self.cpu.load_program(&res);
            if !self.config.cli_args.trim().is_empty() {
                self.cpu.set_command_line_args(&self.config.cli_args);
            }
            self.devices.reset(&mut self.cpu.port_bus, true);

            // Activate #start=...# virtual devices in the background (without auto-popping windows)
            if self.config.auto_open_devices {
                let start_devs = parse_start_directives(&src);
                for dev in start_devs {
                    self.devices.activate(dev, &mut self.cpu.port_bus);
                    if open_emulator {
                        self.dev_wins.present_device(dev);
                    }
                }
            }

            set_entry_text(
                self.emu_win.disasm_addr_entry,
                &format!("{:04X}:{:04X}", self.cpu.regs.cs, self.cpu.regs.ip),
            );
            set_label_text(
                self.main_win.status_lbl,
                &format!("Compiled OK ({} bytes)", res.binary.len()),
            );
            self.last_asm = Some(res);
            self.aux.sync_vars(self.last_asm.as_ref(), &self.cpu);
            debug_ext::program_loaded(self, open_emulator);
            if open_emulator {
                self.emu_win.win.present();
            }
        } else {
            set_label_text(self.main_win.status_lbl, "Compilation failed (see output)");
            self.last_asm = Some(res);
            self.aux.sync_vars(self.last_asm.as_ref(), &self.cpu);
            debug_ext::program_gone(self);
        }

        set_output_text(self.main_win.output_tv, &out);
        self.refresh_all();
    }

    pub unsafe fn compile_with_fasm(&mut self, open_emulator: bool) {
        self.stop_running();
        let src = get_text_view_text(self.main_win.editor_tv);
        self.last_source = src.clone();

        let Some(fasm_bin) = crate::platform::find_fasm_executable(&self.config.fasm_path) else {
            let msg = "FASM executable not found.\n\
                Install `fasm` (Linux/Windows) or `fasmg` (macOS/Linux/Windows) and ensure it is in PATH,\n\
                or set its path under Tools -> Options -> FASM Binary.\n";
            set_output_text(self.main_win.output_tv, msg);
            set_label_text(self.main_win.status_lbl, "FASM binary not found (see output)");
            return;
        };

        let tmp = std::env::temp_dir();
        let src_path = tmp.join("emu8086_fasm_input.asm");
        let out_path = tmp.join("emu8086_fasm_output.bin");
        let _ = std::fs::remove_file(&out_path);
        if let Err(e) = std::fs::write(&src_path, &src) {
            set_output_text(self.main_win.output_tv, &format!("Write temp ASM failed: {}\n", e));
            return;
        }

        let output = retroproc_editor::lsp_client::background_command(&fasm_bin)
            .arg(&src_path)
            .arg(&out_path)
            .output();
        let Ok(out) = output else {
            set_output_text(
                self.main_win.output_tv,
                &format!("Failed to launch FASM at {}\n", fasm_bin.display()),
            );
            return;
        };
        let stdout_s = String::from_utf8_lossy(&out.stdout);
        let stderr_s = String::from_utf8_lossy(&out.stderr);
        if !out.status.success() || !out_path.is_file() {
            set_output_text(
                self.main_win.output_tv,
                &format!("FASM failed:\n{}{}\n", stdout_s, stderr_s),
            );
            set_label_text(self.main_win.status_lbl, "FASM compilation failed");
            return;
        }

        let bytes = match std::fs::read(&out_path) {
            Ok(b) => b,
            Err(e) => {
                set_output_text(self.main_win.output_tv, &format!("Read FASM output failed: {}\n", e));
                return;
            }
        };

        let upper = src.to_ascii_uppercase();
        let is_com = upper.contains("#MAKE_COM#") || upper.contains("ORG 100H") || upper.contains("ORG 0X100");
        let is_boot = upper.contains("#MAKE_BOOT#") || upper.contains("ORG 7C00H");
        let (fmt, seg, off) = if is_boot {
            (crate::types::OutputFormat::Boot, 0x0000, 0x7C00)
        } else if is_com {
            (crate::types::OutputFormat::Com, 0x0700, 0x0100)
        } else {
            (crate::types::OutputFormat::Bin, 0x0700, 0x0100)
        };

        let mut init = crate::types::RegisterState::default();
        init.cs = seg;
        init.ds = seg;
        init.es = seg;
        init.ss = seg;
        init.ip = off;
        let parsed_devs = parse_start_directives(&src);
        let byte_len = bytes.len();
        let res = AssemblerResult {
            ok: true,
            format: fmt,
            binary: bytes.clone(),
            code_image: bytes,
            load_segment: seg,
            load_offset: off,
            initial_registers: init,
            relocations: Vec::new(),
            binf: None,
            symbols: Vec::new(),
            listing: Vec::new(),
            line_to_addr: Default::default(),
            addr_to_line: Default::default(),
            start_devices: parsed_devs.iter().map(|d| format!("{:?}", d)).collect(),
            errors: Vec::new(),
            listing_text: format!(
                "FASM ({}) binary: {} bytes\n{}{}",
                fasm_bin.display(),
                byte_len,
                stdout_s,
                stderr_s
            ),
            symbol_text: String::from("(FASM external mode)"),
        };

        self.cpu.load_program(&res);
        if !self.config.cli_args.trim().is_empty() {
            self.cpu.set_command_line_args(&self.config.cli_args);
        }
        self.devices.reset(&mut self.cpu.port_bus, true);
        if self.config.auto_open_devices {
            for dev in parsed_devs {
                self.devices.activate(dev, &mut self.cpu.port_bus);
                if open_emulator {
                    self.dev_wins.present_device(dev);
                }
            }
        }
        set_output_text(
            self.main_win.output_tv,
            &format!("FASM compiled OK ({} bytes) via {}\n{}", res.binary.len(), fasm_bin.display(), stdout_s),
        );
        set_label_text(
            self.main_win.status_lbl,
            &format!("FASM OK ({} bytes)", res.binary.len()),
        );
        self.last_asm = Some(res);
        self.aux.sync_vars(self.last_asm.as_ref(), &self.cpu);
        debug_ext::program_loaded(self, open_emulator);
        if open_emulator {
            self.emu_win.win.present();
        }
        self.refresh_all();
    }

    pub unsafe fn auto_open_port_devices(&mut self) {
        let ports = self.cpu.last_step_ports.clone();
        for port in ports {
            if let Some(dev) = device_for_port(port) {
                let was_active = self.devices.is_active(dev);
                self.devices.activate(dev, &mut self.cpu.port_bus);
                if !was_active && self.config.auto_open_devices {
                    self.dev_wins.present_device(dev);
                }
            }
        }
    }

    pub unsafe fn step_once_and_tick(&mut self) {
        self.run_towards(Goal::Step);
        self.refresh_all();
    }

    pub unsafe fn start_running(&mut self) {
        if self.running {
            return;
        }
        let goal = self.pending_goal.take().unwrap_or(Goal::Continue);
        // If previous execution already halted or errored, restart cleanly from the loaded program
        if self.cpu.has_ended() {
            self.cpu.reload();
            self.devices.reset(&mut self.cpu.port_bus, true);
        }
        self.run_towards(goal);
    }

    /// Runs until the goal, a breakpoint or the end. A short run is over when this returns; a
    /// longer one goes on in a timer, so the windows stay usable and it can be paused.
    pub unsafe fn run_towards(&mut self, goal: Goal) {
        self.stop_running();
        self.emu_win.stop_note.clear();
        if goal == Goal::Continue || goal == Goal::Step {
            self.cpu.check_entry_breakpoint();
        }
        self.goal = goal;
        self.running = true;
        set_label_text(self.main_win.status_lbl, "Running");
        // A delay shows every step of a run, but stepping over a call is one action.
        let slow = goal == Goal::Continue && self.step_delay_ms > 0;
        if !slow {
            self.run_slice(FIRST_SLICE);
        }
        if self.running {
            let interval = if slow { self.step_delay_ms.max(10) } else { SLICE_INTERVAL_MS };
            self.run_timer_id = Some(g_timeout_add(interval, on_run_tick, std::ptr::null_mut()));
        }
    }

    unsafe fn run_slice(&mut self, time: Duration) {
        let single = self.goal == Goal::Step;
        let condition = if single { None } else { self.cpu.active_stop_condition() };
        let slow = self.goal == Goal::Continue && self.step_delay_ms > 0;
        let steps = match self.step_delay_ms {
            _ if single => 1,
            _ if !slow => 200,
            0..=10 => 25,
            _ => 1,
        };
        let end = Instant::now() + time;
        let (stop, res) = loop {
            let (stop, res) = self.cpu.run_goal(&mut self.goal, condition.as_deref(), steps);
            if stop != Stop::Budget || slow || Instant::now() >= end {
                break (stop, res);
            }
        };
        self.devices.tick_all_once(&mut self.cpu.port_bus);
        self.auto_open_port_devices();
        if stop != Stop::Budget {
            self.run_ended(stop, res);
        }
    }

    unsafe fn run_ended(&mut self, stop: Stop, res: StepResult) {
        let goal = self.goal;
        self.stop_running();
        match stop {
            Stop::WaitingKey if goal != Goal::Step => {
                self.resume_after_key = true;
                self.pending_goal = Some(goal);
            }
            Stop::Error => {
                if let Some(err) = res.error {
                    set_output_text(self.main_win.output_tv, &err);
                    set_label_text(self.main_win.status_lbl, "Runtime Error (see dialog/output)");
                    g_timeout_add(1, on_show_runtime_error_dialog, std::ptr::null_mut());
                }
            }
            _ => debug_ext::stopped(self, stop),
        }
    }

    pub unsafe fn stop_running(&mut self) {
        if self.running {
            set_label_text(self.main_win.status_lbl, "Paused");
        }
        self.running = false;
        self.resume_after_key = false;
        self.pending_goal = None;
        self.cpu.mark_paused();
        if let Some(id) = self.run_timer_id.take() {
            g_source_remove(id);
        }
    }

    pub unsafe fn refresh_all(&mut self) {
        self.last_refresh = Instant::now();
        let reg_changed = self.emu_win.refresh(&self.cpu, self.running);
        self.screen_win.refresh(self.cpu.screen.mode, self.cpu.status);
        let aux_changed = self
            .aux
            .refresh(&self.cpu, self.last_asm.as_ref(), &self.last_source);
        self.dev_wins.refresh_all(&self.devices, &self.cpu);
        self.refresh_taskbar();
        ext::cpu_refreshed(self);
        if reg_changed || aux_changed {
            if let Some(id) = self.highlight_timer_id.take() {
                g_source_remove(id);
            }
            let id = g_timeout_add(1000, on_clear_highlights_tick, std::ptr::null_mut());
            self.highlight_timer_id = Some(id);
        }
        self.sync_editor_exec_line();
    }

    /// Marks the instruction at CS:IP in the main editor while the emulator window is open,
    /// as long as the editor still holds the exact source that was compiled.
    pub unsafe fn sync_editor_exec_line(&self) {
        let line = if gtk_widget_get_visible(self.emu_win.win.window) != 0
            && self.main_win.tabs.active().text() == self.last_source
        {
            self.last_asm.as_ref().filter(|r| r.ok).and_then(|r| {
                let phys = crate::types::phys_addr(self.cpu.regs.cs, self.cpu.regs.ip) as u32;
                r.addr_to_line.get(&phys).copied()
            })
        } else {
            None
        };
        let tv = self.main_win.editor_tv;
        let buf = gtk_text_view_get_buffer(tv);
        let tag = cstr("exec_line");
        let mut s = GtkTextIter::default();
        let mut e = GtkTextIter::default();
        gtk_text_buffer_get_start_iter(buf, &mut s);
        gtk_text_buffer_get_end_iter(buf, &mut e);
        gtk_text_buffer_remove_tag_by_name(buf, tag.as_ptr(), &s, &e);
        if let Some(ln) = line {
            gtk_text_buffer_get_iter_at_line(buf, &mut s, (ln - 1) as libc::c_int);
            gtk_text_buffer_get_iter_at_line(buf, &mut e, (ln - 1) as libc::c_int);
            gtk_text_iter_forward_to_line_end(&mut e);
            gtk_text_buffer_apply_tag_by_name(buf, tag.as_ptr(), &s, &e);
            if self.editor_exec_line.get() != Some(ln) {
                // Scrolled in an idle callback, once the new tag has been laid out; an immediate
                // scroll used estimated line heights and could leave the line half visible.
                EXEC_SCROLL_LINE.with(|c| c.set(Some(ln)));
                g_idle_add(on_scroll_exec_line_idle, std::ptr::null_mut());
            }
        }
        self.editor_exec_line.set(line);
    }
}

thread_local! {
    static EXEC_SCROLL_LINE: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// Brings the executing line fully into view with a margin; does nothing if it already is.
unsafe extern "C" fn on_scroll_exec_line_idle(_data: gpointer) -> gboolean {
    if let Some(ln) = EXEC_SCROLL_LINE.with(|c| c.take()) {
        with_app(|app| {
            let tv = app.main_win.editor_tv;
            if tv.is_null() || app.editor_exec_line.get() != Some(ln) {
                return;
            }
            let buf = gtk_text_view_get_buffer(tv);
            let mut it = GtkTextIter::default();
            gtk_text_buffer_get_iter_at_line(buf, &mut it, (ln - 1) as libc::c_int);
            gtk_text_view_scroll_to_iter(tv, &mut it, 0.1, GFALSE, 0.0, 0.0);
        });
    }
    GFALSE
}

unsafe extern "C" fn on_clear_highlights_tick(_data: gpointer) -> gboolean {
    with_app_mut(|app| {
        app.highlight_timer_id = None;
        app.emu_win.clear_change_highlights();
        app.aux.clear_change_highlights();
    });
    GFALSE
}

fn on_window_state_changed() {
    unsafe {
        APP.with(|cell| {
            if let Ok(borrow) = cell.try_borrow() {
                if let Some(app) = borrow.as_ref() {
                    app.refresh_taskbar();
                    app.sync_editor_exec_line();
                }
            }
        });
    }
}

unsafe extern "C" fn on_run_tick(_data: gpointer) -> gboolean {
    let mut keep = GFALSE;
    with_app_mut(|app| {
        if !app.running {
            return;
        }
        // Returning false removes this timer; `stop_running` must not remove it as well.
        let timer = app.run_timer_id.take();
        app.run_slice(SLICE);
        if app.running {
            app.run_timer_id = timer;
            keep = GTRUE;
        }
        if !app.running || app.step_delay_ms > 0 || app.last_refresh.elapsed() >= REFRESH_INTERVAL {
            app.refresh_all();
        }
    });
    keep
}

unsafe extern "C" fn on_show_runtime_error_dialog(_data: gpointer) -> gboolean {
    let mut err_info: Option<(*mut GtkWindow, String)> = None;
    with_app(|app| {
        if let Some(ref err) = app.cpu.error_message {
            err_info = Some((app.emu_win.win.window, err.clone()));
        }
    });
    if let Some((parent, err)) = err_info {
        show_error_dialog(parent, "RetroProc Runtime Error", &err);
    }
    GFALSE
}

pub fn run_native_gui() {
    // Prefer X11/XWayland when DISPLAY is present so GTK3 gtk_window_move works reliably
    // for multi-window non-overlapping placement (native Wayland ignores window positioning).
    if std::env::var_os("GDK_BACKEND").is_none() && std::env::var_os("DISPLAY").is_some() {
        std::env::set_var("GDK_BACKEND", "x11,wayland");
    }
    unsafe {
        let mut argc = 0;
        let mut argv: *mut *mut libc::c_char = std::ptr::null_mut();
        if gtk_init_check(&mut argc, &mut argv) == GFALSE {
            eprintln!("Failed to initialize GTK3 display.");
            std::process::exit(1);
        }
        install_win95_theme();
        let app = NativeGuiApp::new();
        app.main_win.win.present_at(24, 36);
        frm_main::init_keyboard(&app.main_win);
        app.refresh_taskbar();
        APP.with(|cell| {
            *cell.borrow_mut() = Some(app);
        });
        ext::init();
        projects::choose_default_projects_dir();
        session::restore_on_startup();
        welcome::open_at_startup();
        gtk_main();
    }
}

/// Headless/Display screenshot verification harness:
/// Opens key Win95 windows, compiles & runs a multi-device sample,
/// flushes GTK3 layout/draw events, and renders PNG screenshots into `out_dir`.
pub fn run_screenshot_verification(out_dir: &Path) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;
    unsafe {
        let mut argc = 0;
        let mut argv: *mut *mut libc::c_char = std::ptr::null_mut();
        if gtk_init_check(&mut argc, &mut argv) == GFALSE {
            return Err("gtk_init_check failed (no DISPLAY)".into());
        }
        install_win95_theme();
        let app = NativeGuiApp::new();

        // Showcase program testing Screen (INT 21h) + LED + Traffic + Stepper + Thermometer + Robot
        let demo = r#"#start=led_display.exe#
#start=traffic_lights.exe#
#start=stepper_motor.exe#
#start=thermometer.exe#
#start=robot.exe#
name "win95_verify"
org 100h

mov ah, 09h
mov dx, offset msg
int 21h

mov ax, 408
out 199, ax

mov ax, 0249h
out 4, ax

mov al, 03h
out 7, al

mov al, 1
out 127, al

mov al, 1
out 9, al

mov ax, 1234h
mov bx, 0056h
add ax, bx
hlt

msg db 'Pure Rust Native Win95 emu8086 v4.08 - Screen OK!$'
SAYI dw 51827
BASAMAKLAR dw 5, 1, 8, 2, 7
ASCII db "51827"
arr: db 1, 2, 3
K EQU 42
"#;
        app.main_win.set_editor_source(demo, app.config.syntax_highlighting);
        APP.with(|cell| {
            *cell.borrow_mut() = Some(app);
        });
        ext::init();

        with_app_mut(|a| {
            a.compile_current(true);
            // Reset and step only 4 instructions so CS:IP is in the middle of the program for Disassembly highlight,
            // or run to completion and reset disasm_addr_entry to 0700:0100 so the whole program disassembly is visible!
            let _ = a.cpu.run_batch(100);
            a.devices.tick_all_once(&mut a.cpu.port_bus);
            set_entry_text(a.emu_win.disasm_addr_entry, "0700:0100");
            a.screen_win.win.present();
            a.aux.flags_win.present();
            a.aux.alu_win.present();
            a.aux.fpu_win.present();
            a.aux.mem_win.present();
            a.aux.vars_win.present();
            a.aux.stack_win.present();
            a.aux.show_ext_register("AX", &a.cpu);
            a.tools.evaluator.present();
            a.tools.ascii_win.present();
            a.dev_wins.led_win.present();
            a.dev_wins.traffic_win.present();
            a.dev_wins.stepper_win.present();
            a.dev_wins.robot_win.present();
            a.dev_wins.thermo_win.present();
            a.main_win.win.present();
            a.refresh_all();
            a.help_win.open_with_query("INT 21h");
            a.history_win.open(&a.main_win.tabs);
        });

        flush_gtk_events();
        flush_gtk_events();
        flush_gtk_events();

        let mut targets: Vec<(&'static str, *mut GtkWidget)> = Vec::new();
        with_app(|a| {
            targets.extend_from_slice(&[
                // First, while the search matches are still highlighted.
                ("18_frmHelp.png", a.help_win.win.window),
                ("01_frmMain.png", a.main_win.win.window),
                ("02_frmEmulation.png", a.emu_win.win.window),
                ("03_frmScreen.png", a.screen_win.win.window),
                ("04_frmFLAGS.png", a.aux.flags_win.window),
                ("05_ALU.png", a.aux.alu_win.window),
                ("06_LED_Display.png", a.dev_wins.led_win.window),
                ("07_Traffic_Lights.png", a.dev_wins.traffic_win.window),
                ("08_Stepper_Motor.png", a.dev_wins.stepper_win.window),
                ("09_Robot.png", a.dev_wins.robot_win.window),
                ("10_Thermometer.png", a.dev_wins.thermo_win.window),
                ("11_frmFPU.png", a.aux.fpu_win.window),
                ("12_frmMemory_RAM.png", a.aux.mem_win.window),
                ("13_frmVars.png", a.aux.vars_win.window),
                ("14_frmExtendedViewer.png", a.aux.ext_win.window),
                ("15_frmStack.png", a.aux.stack_win.window),
                ("16_frmCodeHistory.png", a.history_win.win.window),
                ("17_ASCII_Table.png", a.tools.ascii_win.window),
            ]);
        });

        let mut saved = Vec::new();
        for (name, widget) in targets {
            gtk_widget_queue_draw(widget);
            flush_gtk_events();
        flush_gtk_events();
        flush_gtk_events();
            let p = out_dir.join(name);
            let p_str = p.to_string_lossy().into_owned();
            if capture_widget_png(widget, &p_str).is_ok() {
                saved.push(p_str);
            }
        }
        Ok(saved)
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ContextWindows {
    pub devices: Vec<VirtualDeviceId>,
    pub open_screen: bool,
    pub open_stack: bool,
    pub open_fpu: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmartLayout {
    pub primary: (i32, i32),
    pub satellites: Vec<(i32, i32)>,
}

/// Computes non-overlapping desktop coordinates for the primary window (left) and
/// satellite hardware/auxiliary windows (packed into right-side shelves, wrapping to
/// bottom shelf below the primary window when vertical space fills up).
pub fn compute_smart_layout(
    screen_w: i32,
    screen_h: i32,
    primary_size: (i32, i32),
    satellites: &[(i32, i32)],
) -> SmartLayout {
    const MARGIN_X: i32 = 24;
    const MARGIN_Y: i32 = 36;
    const GAP: i32 = 14;
    const TITLEBAR_PAD: i32 = 32;

    let sw = screen_w.max(800);
    let sh = screen_h.max(600);
    let primary = (MARGIN_X, MARGIN_Y);

    let right_zone_x = MARGIN_X + primary_size.0 + GAP;
    let right_zone_avail = sw - right_zone_x - MARGIN_X;
    let bottom_zone_y = MARGIN_Y + primary_size.1 + TITLEBAR_PAD + GAP;

    let mut placed = Vec::with_capacity(satellites.len());
    let mut cur_x = if right_zone_avail >= 260 {
        right_zone_x
    } else {
        MARGIN_X
    };
    let mut zone_left = cur_x;
    let mut cur_y = if right_zone_avail >= 260 {
        MARGIN_Y
    } else {
        bottom_zone_y
    };
    let mut row_max_h = 0i32;

    for &(w, h) in satellites {
        let eff_h = h + TITLEBAR_PAD;
        // Wrap to next row if this window exceeds the right screen edge
        if cur_x > zone_left && cur_x + w + MARGIN_X > sw {
            cur_x = zone_left;
            cur_y += row_max_h + GAP;
            row_max_h = 0;
        }
        // If right column overflows vertically, spill into the bottom strip under primary
        if zone_left == right_zone_x && cur_y + eff_h + MARGIN_Y > sh && bottom_zone_y < sh {
            zone_left = MARGIN_X;
            cur_x = MARGIN_X;
            cur_y = bottom_zone_y.max(cur_y);
            row_max_h = 0;
        }

        let clamped_x = cur_x.clamp(MARGIN_X, (sw - w - MARGIN_X).max(MARGIN_X));
        let clamped_y = cur_y.clamp(MARGIN_Y, (sh - eff_h - MARGIN_Y).max(MARGIN_Y));
        placed.push((clamped_x, clamped_y));

        cur_x += w + GAP;
        row_max_h = row_max_h.max(eff_h);
    }

    SmartLayout {
        primary,
        satellites: placed,
    }
}

pub fn device_for_port(port: u16) -> Option<VirtualDeviceId> {
    match port {
        199 => Some(VirtualDeviceId::LedDisplay),
        4 => Some(VirtualDeviceId::TrafficLights),
        7 => Some(VirtualDeviceId::StepperMotor),
        9 | 10 | 11 => Some(VirtualDeviceId::Robot),
        125 | 127 => Some(VirtualDeviceId::Thermometer),
        130 => Some(VirtualDeviceId::Printer),
        110 | 112 => Some(VirtualDeviceId::Simple),
        _ => None,
    }
}

fn push_unique_dev(devs: &mut Vec<VirtualDeviceId>, dev: VirtualDeviceId) {
    if !devs.contains(&dev) {
        devs.push(dev);
    }
}

fn parse_port_token(tok: &str) -> Option<u16> {
    let t = tok.trim();
    if let Some(hex) = t.strip_prefix("0X") {
        u16::from_str_radix(hex, 16).ok()
    } else if let Some(hex) = t.strip_suffix('H') {
        u16::from_str_radix(hex, 16).ok()
    } else {
        t.parse::<u16>().ok()
    }
}

fn strip_comments_and_strings(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut quote: Option<char> = None;
    for ch in line.chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
            out.push(' ');
        } else if ch == ';' {
            break;
        } else if ch == '\'' || ch == '"' {
            quote = Some(ch);
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn detect_context_windows(src: &str) -> ContextWindows {
    let mut ctx = ContextWindows::default();
    let mut last_dx_port: Option<u16> = None;
    let mut saw_mode_13h = false;

    for raw_line in src.lines() {
        let cleaned = strip_comments_and_strings(raw_line);
        let code = cleaned.trim();
        if code.is_empty() {
            continue;
        }
        let upper = code.to_ascii_uppercase();
        let tokens: Vec<&str> = upper
            .split(|c: char| c.is_ascii_whitespace() || c == ',' || c == ':')
            .filter(|s| !s.is_empty())
            .collect();
        if tokens.is_empty() {
            continue;
        }

        if upper.contains("B800") {
            ctx.open_screen = true;
        }
        if upper.contains("A000") {
            ctx.open_screen = true;
            push_unique_dev(&mut ctx.devices, VirtualDeviceId::VgaState);
        }

        for (i, &tok) in tokens.iter().enumerate() {
            match tok {
                "MOV" => {
                    if let (Some(&dst), Some(&val)) = (tokens.get(i + 1), tokens.get(i + 2)) {
                        if dst == "DX" {
                            last_dx_port = parse_port_token(val);
                        }
                        if (dst == "AL" || dst == "AX")
                            && (val == "13H" || val == "0013H" || val == "0X13")
                        {
                            saw_mode_13h = true;
                        }
                    }
                }
                "OUT" => {
                    if let Some(&port_tok) = tokens.get(i + 1) {
                        let port_opt = if port_tok == "DX" {
                            last_dx_port
                        } else {
                            parse_port_token(port_tok)
                        };
                        if let Some(port) = port_opt {
                            if let Some(dev) = device_for_port(port) {
                                push_unique_dev(&mut ctx.devices, dev);
                            }
                        }
                    }
                }
                "IN" => {
                    // `IN AL, 125` or `IN AL, DX` or `IN 125`
                    for offset in [1usize, 2usize] {
                        if let Some(&port_tok) = tokens.get(i + offset) {
                            let port_opt = if port_tok == "DX" {
                                last_dx_port
                            } else {
                                parse_port_token(port_tok)
                            };
                            if let Some(port) = port_opt {
                                if let Some(dev) = device_for_port(port) {
                                    push_unique_dev(&mut ctx.devices, dev);
                                }
                            }
                        }
                    }
                }
                "INT" => {
                    if let Some(&vec_tok) = tokens.get(i + 1) {
                        if matches!(vec_tok, "10H" | "10" | "16H" | "16" | "21H" | "21") {
                            ctx.open_screen = true;
                        }
                        if matches!(vec_tok, "10H" | "10") && saw_mode_13h {
                            push_unique_dev(&mut ctx.devices, VirtualDeviceId::VgaState);
                        }
                    }
                }
                "PRINT" | "PRINTN" | "PUTC" | "PTHIS" | "CLEAR_SCREEN" | "GET_STRING"
                | "PRINT_STRING" | "SCAN_NUM" | "PRINT_NUM" | "PRINT_NUM_UNS" => {
                    ctx.open_screen = true;
                }
                "PUSH" | "CALL" => {
                    ctx.open_stack = true;
                }
                "FINIT" | "FNINIT" | "FLD" | "FILD" | "FST" | "FSTP" | "FADD" | "FSUB"
                | "FMUL" | "FDIV" | "FSQRT" | "FSIN" | "FCOS" => {
                    ctx.open_fpu = true;
                }
                _ => {}
            }
        }
    }

    ctx
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gui::frm_main::tokenize_8086_for_highlight;
    use crate::types::CpuStatus;

    fn rects_overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
        a.0 < b.0 + b.2 && a.0 + a.2 > b.0 && a.1 < b.1 + b.3 && a.1 + a.3 > b.1
    }

    #[test]
    fn test_syntax_tokenizer_tags() {
        let src = "mov ax, 1234h ; comment\nmsg db 'hi'\n";
        let spans = tokenize_8086_for_highlight(src);
        assert!(spans.iter().any(|&(_, _, t)| t == "inst"));
        assert!(spans.iter().any(|&(_, _, t)| t == "reg"));
        assert!(spans.iter().any(|&(_, _, t)| t == "num"));
        assert!(spans.iter().any(|&(_, _, t)| t == "comment"));
        assert!(spans.iter().any(|&(_, _, t)| t == "str"));
    }

    #[test]
    fn test_detect_context_windows_ignores_comments_and_strings() {
        let src = "; out 199, ax\nmsg db 'out 7, al'\nmov ax, 1\nout 4, ax\nin al, 125\nint 21h\npush ax\n";
        let ctx = detect_context_windows(src);
        assert!(!ctx.devices.contains(&VirtualDeviceId::LedDisplay));
        assert!(!ctx.devices.contains(&VirtualDeviceId::StepperMotor));
        assert!(ctx.devices.contains(&VirtualDeviceId::TrafficLights));
        assert!(ctx.devices.contains(&VirtualDeviceId::Thermometer));
        assert!(ctx.open_screen);
        assert!(ctx.open_stack);
        assert!(!ctx.open_fpu);
    }

    #[test]
    fn test_detect_context_windows_vga_dx_port_fpu_and_macros() {
        let src = "mov dx, 199\nout dx, ax\nmov al, 13h\nint 10h\nfinit\nfld1\nprint 'hi'\n";
        let ctx = detect_context_windows(src);
        assert!(ctx.devices.contains(&VirtualDeviceId::LedDisplay));
        assert!(ctx.devices.contains(&VirtualDeviceId::VgaState));
        assert!(ctx.open_screen);
        assert!(ctx.open_fpu);
    }

    #[test]
    fn test_smart_layout_zero_overlap_multi_device() {
        let primary = (760, 560);
        let sats = vec![(540, 320), (340, 150), (300, 290), (300, 300)];
        let layout = compute_smart_layout(1920, 1080, primary, &sats);
        let mut all_rects = vec![(layout.primary.0, layout.primary.1, primary.0, primary.1)];
        for ((x, y), (w, h)) in layout.satellites.iter().zip(sats.iter()) {
            all_rects.push((*x, *y, *w, *h));
        }
        for i in 0..all_rects.len() {
            for j in (i + 1)..all_rects.len() {
                assert!(
                    !rects_overlap(all_rects[i], all_rects[j]),
                    "windows {i} {:?} and {j} {:?} overlap",
                    all_rects[i],
                    all_rects[j]
                );
            }
        }
    }

    #[test]
    fn test_int21_ah09_missing_dollar_terminator_errors_like_emu8086() {
        let src = r#"org 100h
mov cx, 5
lea si, sayilar
dongu:
  lea bx, genis
  mov ax, 0
  mov al, [si]
  CBW
  add bx, cx
  mov [bx], ax
  mov ah, 09h
  mov dx, ax
  int 21h
  inc si
  inc bx
  mov toplam, ax
loop dongu
ret
sayilar db 100, 90, -120, 110, -70
genis dw 0, 0, 0, 0, 0
toplam dw 0
"#;
        let asm = assemble(src);
        assert!(asm.ok, "assembly failed: {:?}", asm.errors);
        let mut cpu = Cpu8086::new();
        cpu.load_program(&asm);
        let res = cpu.run_batch(200);
        assert_eq!(res.status, CpuStatus::Error);
        let msg = res.error.unwrap_or_default();
        assert!(
            msg.contains("INT 21h, AH=09h") && msg.contains("byte 24h not found after 2000 bytes."),
            "unexpected error: {msg}"
        );
    }

    #[test]
    fn test_device_for_port_mapping() {
        assert_eq!(device_for_port(199), Some(VirtualDeviceId::LedDisplay));
        assert_eq!(device_for_port(4), Some(VirtualDeviceId::TrafficLights));
        assert_eq!(device_for_port(7), Some(VirtualDeviceId::StepperMotor));
        assert_eq!(device_for_port(9), Some(VirtualDeviceId::Robot));
        assert_eq!(device_for_port(125), Some(VirtualDeviceId::Thermometer));
        assert_eq!(device_for_port(127), Some(VirtualDeviceId::Thermometer));
        assert_eq!(device_for_port(130), Some(VirtualDeviceId::Printer));
        assert_eq!(device_for_port(110), Some(VirtualDeviceId::Simple));
        assert_eq!(device_for_port(112), Some(VirtualDeviceId::Simple));
        assert_eq!(device_for_port(999), None);
    }
}
