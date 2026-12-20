use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VirtualDeviceId {
    LedDisplay,
    TrafficLights,
    StepperMotor,
    Thermometer,
    Robot,
    Printer,
    Simple,
    VgaState,
}

pub const ALL_DEVICE_IDS: [VirtualDeviceId; 8] = [
    VirtualDeviceId::LedDisplay,
    VirtualDeviceId::TrafficLights,
    VirtualDeviceId::StepperMotor,
    VirtualDeviceId::Thermometer,
    VirtualDeviceId::Robot,
    VirtualDeviceId::Printer,
    VirtualDeviceId::Simple,
    VirtualDeviceId::VgaState,
];

impl VirtualDeviceId {
    pub fn as_str(&self) -> &'static str {
        match self {
            VirtualDeviceId::LedDisplay => "led_display",
            VirtualDeviceId::TrafficLights => "traffic_lights",
            VirtualDeviceId::StepperMotor => "stepper_motor",
            VirtualDeviceId::Thermometer => "thermometer",
            VirtualDeviceId::Robot => "robot",
            VirtualDeviceId::Printer => "printer",
            VirtualDeviceId::Simple => "simple",
            VirtualDeviceId::VgaState => "vga_state",
        }
    }
}

pub fn resolve_device_id(raw_name: &str) -> Option<VirtualDeviceId> {
    let trimmed = raw_name
        .trim()
        .trim_matches(|c| c == '"' || c == '\'' || c == '#');
    let base = trimmed.rsplit(|c| c == '\\' || c == '/').next().unwrap_or("");
    let lower = base.to_ascii_lowercase();
    let cleaned = lower.strip_suffix(".exe").unwrap_or(&lower);
    match cleaned {
        "led_display" | "led" => Some(VirtualDeviceId::LedDisplay),
        "traffic_lights" | "traffic" => Some(VirtualDeviceId::TrafficLights),
        "stepper_motor" | "stepper" => Some(VirtualDeviceId::StepperMotor),
        "thermometer" => Some(VirtualDeviceId::Thermometer),
        "robot" => Some(VirtualDeviceId::Robot),
        "printer" => Some(VirtualDeviceId::Printer),
        "simple" | "simple_io" => Some(VirtualDeviceId::Simple),
        "vga_state" | "vga" => Some(VirtualDeviceId::VgaState),
        _ => None,
    }
}

pub fn parse_start_directives(source: &str) -> Vec<VirtualDeviceId> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for line in source.lines() {
        let lower = line.to_ascii_lowercase();
        let mut search_from = 0;
        while let Some(rel_idx) = lower[search_from..].find("#start=") {
            let start_idx = search_from + rel_idx + "#start=".len();
            if let Some(end_rel) = lower[start_idx..].find('#') {
                let raw = &line[start_idx..start_idx + end_rel];
                if let Some(id) = resolve_device_id(raw) {
                    if seen.insert(id) {
                        found.push(id);
                    }
                }
                search_from = start_idx + end_rel + 1;
            } else {
                break;
            }
        }
    }
    found
}

#[inline]
pub fn to_signed16(u: u16) -> i16 {
    u as i16
}

#[inline]
pub fn to_signed8(u: u8) -> i8 {
    u as i8
}

// ============================================================================
// PortBus (64K I/O port space + 256-byte HW interrupt vector)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortBusSnapshot {
    pub ports: Vec<u8>,
    pub hw_interrupts: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct PortBus {
    pub ports: Vec<u8>,
    pub hw_interrupts: Vec<u8>,
}

impl Default for PortBus {
    fn default() -> Self {
        Self::new()
    }
}

impl PortBus {
    pub fn new() -> Self {
        Self {
            ports: vec![0u8; 65536],
            hw_interrupts: vec![0u8; 256],
        }
    }

    #[inline]
    pub fn read_byte(&self, port: u16) -> u8 {
        self.ports[port as usize]
    }

    #[inline]
    pub fn write_byte(&mut self, port: u16, value: u8) {
        self.ports[port as usize] = value;
    }

    #[inline]
    pub fn read_word(&self, port: u16) -> u16 {
        let p_hi = port.wrapping_add(1);
        (self.ports[port as usize] as u16) | ((self.ports[p_hi as usize] as u16) << 8)
    }

    #[inline]
    pub fn write_word(&mut self, port: u16, value: u16) {
        let p_hi = port.wrapping_add(1);
        self.ports[port as usize] = (value & 0xFF) as u8;
        self.ports[p_hi as usize] = ((value >> 8) & 0xFF) as u8;
    }

    #[inline]
    pub fn trigger_hw_interrupt(&mut self, int_num: u8) {
        self.hw_interrupts[int_num as usize] = 0xFF;
    }

    pub fn reset(&mut self) {
        self.ports.fill(0);
        self.hw_interrupts.fill(0);
    }

    pub fn clone_state(&self) -> PortBusSnapshot {
        PortBusSnapshot {
            ports: self.ports.clone(),
            hw_interrupts: self.hw_interrupts.clone(),
        }
    }

    pub fn restore_state(&mut self, snapshot: &PortBusSnapshot) {
        if snapshot.ports.len() == self.ports.len() {
            self.ports.copy_from_slice(&snapshot.ports);
        }
        if snapshot.hw_interrupts.len() == self.hw_interrupts.len() {
            self.hw_interrupts.copy_from_slice(&snapshot.hw_interrupts);
        }
    }

    /// Optional file-backed I/O sync (`emu8086.io` 64 KiB + `emu8086.hw` 256 B).
    /// Writes current port state to `io_path` and merges any non-zero IRQ bytes from `hw_path`.
    pub fn sync_io_files(
        &mut self,
        io_path: Option<&std::path::Path>,
        hw_path: Option<&std::path::Path>,
    ) -> std::io::Result<()> {
        if let Some(p) = io_path {
            std::fs::write(p, &self.ports)?;
        }
        if let Some(p) = hw_path {
            if let Ok(bytes) = std::fs::read(p) {
                for (i, &b) in bytes.iter().take(256).enumerate() {
                    if b != 0 {
                        self.hw_interrupts[i] = b;
                    }
                }
            }
            std::fs::write(p, &self.hw_interrupts)?;
        }
        Ok(())
    }
}

// ============================================================================
// 1. LED Display (Ports 199..200, Signed 16-bit Word)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LedDisplayModel {
    pub raw_word: u16,
    pub value: i16,
    pub is_negative: bool,
    pub digits: [u8; 5],
    #[serde(skip)]
    acc_ms: u32,
}

impl Default for LedDisplayModel {
    fn default() -> Self {
        Self::new()
    }
}

impl LedDisplayModel {
    pub const POLL_INTERVAL_MS: u32 = 300;

    pub fn new() -> Self {
        Self {
            raw_word: 0,
            value: 0,
            is_negative: false,
            digits: [0; 5],
            acc_ms: 0,
        }
    }

    pub fn on_activate(&mut self, bus: &PortBus) {
        self.tick_once(bus);
    }

    pub fn tick(&mut self, dt_ms: u32, bus: &PortBus) -> bool {
        self.acc_ms = self.acc_ms.saturating_add(dt_ms);
        let mut changed = false;
        while self.acc_ms >= Self::POLL_INTERVAL_MS {
            self.acc_ms -= Self::POLL_INTERVAL_MS;
            if self.tick_once(bus) {
                changed = true;
            }
        }
        changed
    }

    pub fn tick_once(&mut self, bus: &PortBus) -> bool {
        let raw = bus.read_word(199);
        let signed = to_signed16(raw);
        let changed = raw != self.raw_word || signed != self.value;
        self.raw_word = raw;
        self.value = signed;
        self.is_negative = signed < 0;

        let mut abs_val = (signed as i32).unsigned_abs();
        let d0 = (abs_val % 10) as u8;
        abs_val /= 10;
        let d1 = (abs_val % 10) as u8;
        abs_val /= 10;
        let d2 = (abs_val % 10) as u8;
        abs_val /= 10;
        let d3 = (abs_val % 10) as u8;
        abs_val /= 10;
        let d4 = (abs_val % 10) as u8;
        self.digits = [d4, d3, d2, d1, d0];
        changed
    }

    pub fn reset(&mut self) {
        self.acc_ms = 0;
        self.raw_word = 0;
        self.value = 0;
        self.is_negative = false;
        self.digits = [0; 5];
    }
}

// ============================================================================
// 2. Traffic Lights (Ports 4..5, 12 Lamps + 4 Cars)
// ============================================================================

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CarState {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub stopped: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrafficCars {
    #[serde(rename = "B_T")]
    pub b_t: CarState,
    #[serde(rename = "R_L")]
    pub r_l: CarState,
    #[serde(rename = "T_B")]
    pub t_b: CarState,
    #[serde(rename = "L_R")]
    pub l_r: CarState,
}

impl Default for TrafficCars {
    fn default() -> Self {
        Self {
            b_t: CarState { left: 118, top: 165, width: 16, height: 24, stopped: false },
            r_l: CarState { left: 185, top: 68, width: 24, height: 16, stopped: false },
            t_b: CarState { left: 84, top: 5, width: 16, height: 24, stopped: false },
            l_r: CarState { left: 5, top: 104, width: 24, height: 16, stopped: false },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrafficLightsModel {
    pub word_value: u16,
    pub bits: u16,
    pub cars: TrafficCars,
    #[serde(skip)]
    poll_acc_ms: u32,
    #[serde(skip)]
    car_acc_ms: u32,
}

impl Default for TrafficLightsModel {
    fn default() -> Self {
        Self::new()
    }
}

impl TrafficLightsModel {
    pub const CANVAS_WIDTH: i32 = 218;
    pub const CANVAS_HEIGHT: i32 = 194;
    pub const POLL_INTERVAL_MS: u32 = 111;
    pub const CAR_INTERVAL_MS: u32 = 50;
    pub const CAR_SPEED_PX: i32 = 5;

    pub fn new() -> Self {
        Self {
            word_value: 0,
            bits: 0,
            cars: TrafficCars::default(),
            poll_acc_ms: 0,
            car_acc_ms: 0,
        }
    }

    #[inline]
    pub fn is_lamp_on(&self, bit: u8) -> bool {
        bit < 16 && (self.bits & (1u16 << bit)) != 0
    }

    pub fn on_activate(&mut self, bus: &PortBus) {
        self.poll_lights(bus);
    }

    pub fn tick(&mut self, dt_ms: u32, bus: &PortBus) -> bool {
        let mut changed = false;

        self.poll_acc_ms = self.poll_acc_ms.saturating_add(dt_ms);
        while self.poll_acc_ms >= Self::POLL_INTERVAL_MS {
            self.poll_acc_ms -= Self::POLL_INTERVAL_MS;
            if self.poll_lights(bus) {
                changed = true;
            }
        }

        self.car_acc_ms = self.car_acc_ms.saturating_add(dt_ms);
        while self.car_acc_ms >= Self::CAR_INTERVAL_MS {
            self.car_acc_ms -= Self::CAR_INTERVAL_MS;
            if self.step_cars() {
                changed = true;
            }
        }

        changed
    }

    pub fn tick_once(&mut self, bus: &PortBus) -> bool {
        let lights_changed = self.poll_lights(bus);
        let cars_moved = self.step_cars();
        lights_changed || cars_moved
    }

    fn poll_lights(&mut self, bus: &PortBus) -> bool {
        let w = bus.read_word(4);
        let b = w & 0x0FFF;
        let changed = w != self.word_value || b != self.bits;
        self.word_value = w;
        self.bits = b;
        changed
    }

    fn step_cars(&mut self) -> bool {
        let mut any_moved = false;
        let step = Self::CAR_SPEED_PX;
        let w = Self::CANVAS_WIDTH;
        let h = Self::CANVAS_HEIGHT;

        // B_T: moves upward (-top); bit 2 == 0 stops if top in [134, 140]
        let stop_bt = !self.is_lamp_on(2);
        let bt = &mut self.cars.b_t;
        if stop_bt && bt.top >= 134 && bt.top <= 140 {
            if !bt.stopped {
                bt.stopped = true;
                any_moved = true;
            }
        } else {
            bt.stopped = false;
            bt.top -= step;
            if bt.top < -bt.height - 10 {
                bt.top = h + 10;
            }
            any_moved = true;
        }

        // R_L: moves leftward (-left); bit 5 == 0 stops if left in [159, 165]
        let stop_rl = !self.is_lamp_on(5);
        let rl = &mut self.cars.r_l;
        if stop_rl && rl.left >= 159 && rl.left <= 165 {
            if !rl.stopped {
                rl.stopped = true;
                any_moved = true;
            }
        } else {
            rl.stopped = false;
            rl.left -= step;
            if rl.left < -rl.width - 10 {
                rl.left = w + 10;
            }
            any_moved = true;
        }

        // T_B: moves downward (+top); bit 8 == 0 stops if (top + height) in [37, 43]
        let stop_tb = !self.is_lamp_on(8);
        let tb = &mut self.cars.t_b;
        let tb_bottom = tb.top + tb.height;
        if stop_tb && tb_bottom >= 37 && tb_bottom <= 43 {
            if !tb.stopped {
                tb.stopped = true;
                any_moved = true;
            }
        } else {
            tb.stopped = false;
            tb.top += step;
            if tb.top > h + 10 {
                tb.top = -tb.height - 10;
            }
            any_moved = true;
        }

        // L_R: moves rightward (+left); bit 11 == 0 stops if (left + width) in [58, 64]
        let stop_lr = !self.is_lamp_on(11);
        let lr = &mut self.cars.l_r;
        let lr_right = lr.left + lr.width;
        if stop_lr && lr_right >= 58 && lr_right <= 64 {
            if !lr.stopped {
                lr.stopped = true;
                any_moved = true;
            }
        } else {
            lr.stopped = false;
            lr.left += step;
            if lr.left > w + 10 {
                lr.left = -lr.width - 10;
            }
            any_moved = true;
        }

        any_moved
    }

    pub fn reset(&mut self) {
        self.poll_acc_ms = 0;
        self.car_acc_ms = 0;
        self.word_value = 0;
        self.bits = 0;
        self.cars = TrafficCars::default();
    }
}

// ============================================================================
// 3. Stepper Motor (Port 7, 8x4 Rotor Table + 32-Pos Dot + Bit-7 Handshake)
// ============================================================================

pub const STEPPER_TRANSITION_TABLE: [[(u8, i8); 4]; 8] = [
    // uTEMP = 0 (000b)
    [(0, 0), (1, 0), (2, 0), (3, 0)],
    // uTEMP = 1 (001b)
    [(1, 2), (1, 0), (1, 1), (1, -1)],
    // uTEMP = 2 (010b)
    [(0, 0), (1, 0), (0, -1), (0, 1)],
    // uTEMP = 3 (011b)
    [(3, -1), (3, 1), (3, -2), (3, 0)],
    // uTEMP = 4 (100b)
    [(1, -2), (1, 0), (1, 1), (1, -1)],
    // uTEMP = 5 (101b)
    [(0, 0), (1, 0), (1, 1), (1, -1)],
    // uTEMP = 6 (110b)
    [(2, 1), (2, -1), (2, 0), (2, 2)],
    // uTEMP = 7 (111b)
    [(0, 0), (1, 0), (0, -1), (0, 1)],
];

pub const STEPPER_DOT_POSITIONS: [(u16, u16); 32] = [
    (43, 86), (34, 85), (26, 83), (20, 78), (14, 74), (8, 67), (4, 59), (2, 52),
    (1, 44),  (2, 36),  (3, 27),  (7, 20),  (13, 14), (19, 9), (26, 5), (34, 2),
    (42, 2),  (50, 2),  (58, 5),  (65, 9),  (71, 14), (77, 20),(81, 27),(84, 35),
    (85, 43), (84, 51), (81, 60), (77, 67), (73, 73), (66, 78),(58, 82),(51, 85),
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepperMotorModel {
    pub rotor_state: u8,
    pub dot_pos: u8,
    pub coil_bits: u8,
    pub last_moves: i8,
    pub step_count: u64,
    pub ready: bool,
    pub status_register: u8,
    pub status_register_prev: u8,
    #[serde(skip)]
    acc_ms: u32,
}

impl Default for StepperMotorModel {
    fn default() -> Self {
        Self::new()
    }
}

impl StepperMotorModel {
    pub const POLL_INTERVAL_MS: u32 = 107;

    pub fn new() -> Self {
        Self {
            rotor_state: 0,
            dot_pos: 0,
            coil_bits: 0,
            last_moves: 0,
            step_count: 0,
            ready: true,
            status_register: 0x80,
            status_register_prev: 0x80,
            acc_ms: 0,
        }
    }

    pub fn direction_text(&self) -> &'static str {
        if self.last_moves > 0 {
            "->"
        } else if self.last_moves < 0 {
            "<-"
        } else {
            "-"
        }
    }

    pub fn dot_coords(&self) -> (u16, u16) {
        STEPPER_DOT_POSITIONS[(self.dot_pos as usize) % 32]
    }

    pub fn on_activate(&mut self, bus: &mut PortBus) {
        let current = bus.read_byte(7);
        let u_temp = current & 0x07;
        self.coil_bits = u_temp;
        let with_ready = current | 0x80;
        self.status_register = with_ready;
        self.status_register_prev = with_ready;
        self.ready = true;
        bus.write_byte(7, with_ready);
    }

    pub fn tick(&mut self, dt_ms: u32, bus: &mut PortBus) -> bool {
        self.acc_ms = self.acc_ms.saturating_add(dt_ms);
        let mut changed = false;
        while self.acc_ms >= Self::POLL_INTERVAL_MS {
            self.acc_ms -= Self::POLL_INTERVAL_MS;
            if self.tick_once(bus) {
                changed = true;
            }
        }
        changed
    }

    pub fn tick_once(&mut self, bus: &mut PortBus) -> bool {
        let val = bus.read_byte(7);
        if val == self.status_register_prev {
            return false;
        }

        self.ready = false;
        let u_temp = val & 0x07;
        self.coil_bits = u_temp;

        let (i_new, i_moves) =
            STEPPER_TRANSITION_TABLE[u_temp as usize][(self.rotor_state & 3) as usize];
        self.rotor_state = i_new;
        self.last_moves = i_moves;
        self.dot_pos = ((self.dot_pos as i32 + i_moves as i32).rem_euclid(32)) as u8;
        if i_moves != 0 {
            self.step_count += 1;
        }

        let out_byte = val | 0x80;
        self.status_register = out_byte;
        self.status_register_prev = out_byte;
        bus.write_byte(7, out_byte);
        self.ready = true;
        true
    }

    pub fn reset(&mut self) {
        self.acc_ms = 0;
        self.rotor_state = 0;
        self.dot_pos = 0;
        self.coil_bits = 0;
        self.last_moves = 0;
        self.step_count = 0;
        self.ready = true;
        self.status_register = 0x80;
        self.status_register_prev = 0x80;
    }
}

// ============================================================================
// 4. Thermometer (Ports 125 & 127)
// ============================================================================

pub fn get_mercury_height_px(temp_c: i8) -> u16 {
    let target = temp_c as f64;
    for i in 0..=315u16 {
        let threshold = -65.0 + (i as f64) * 0.587;
        if threshold >= target {
            return i;
        }
    }
    315
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThermometerModel {
    pub temperature: i8,
    pub air_temperature: i8,
    pub is_flame: bool,
    pub flame_blink: bool,
    #[serde(skip)]
    port127_acc_ms: u32,
    #[serde(skip)]
    temp_acc_ms: u32,
    #[serde(skip)]
    anim_acc_ms: u32,
}

impl Default for ThermometerModel {
    fn default() -> Self {
        Self::new()
    }
}

impl ThermometerModel {
    pub const MIN_TEMP: i8 = -65;
    pub const MAX_TEMP: i8 = 120;
    pub const PORT127_POLL_MS: u32 = 20;
    pub const HEAT_INTERVAL_MS: u32 = 200;
    pub const COOL_INTERVAL_MS: u32 = 1000;
    pub const ANIM_INTERVAL_MS: u32 = 500;

    pub fn new() -> Self {
        Self {
            temperature: 0,
            air_temperature: 0,
            is_flame: true,
            flame_blink: true,
            port127_acc_ms: 0,
            temp_acc_ms: 0,
            anim_acc_ms: 0,
        }
    }

    pub fn on_activate(&mut self, bus: &mut PortBus) {
        self.is_flame = true;
        bus.write_byte(127, 1);
        self.write_temperature_port(bus);
    }

    pub fn set_temperature(&mut self, temp_c: i8, bus: &mut PortBus) -> bool {
        if !(Self::MIN_TEMP..=Self::MAX_TEMP).contains(&temp_c) {
            return false;
        }
        let changed = temp_c != self.temperature;
        self.temperature = temp_c;
        self.write_temperature_port(bus);
        changed
    }

    pub fn set_air_temperature(&mut self, temp_c: i8) {
        self.air_temperature = temp_c.clamp(Self::MIN_TEMP, Self::MAX_TEMP);
    }

    pub fn set_flame(&mut self, on: bool, sync_port127: bool, bus: &mut PortBus) -> bool {
        let changed = self.is_flame != on;
        if changed {
            self.is_flame = on;
            self.temp_acc_ms = 0;
            self.flame_blink = on;
        }
        if sync_port127 {
            bus.write_byte(127, if on { 1 } else { 0 });
        }
        changed
    }

    pub fn toggle_flame(&mut self, bus: &mut PortBus) {
        let next = !self.is_flame;
        self.set_flame(next, true, bus);
    }

    #[inline]
    pub fn port125_byte(&self) -> u8 {
        self.temperature as u8
    }

    fn write_temperature_port(&self, bus: &mut PortBus) {
        bus.write_byte(125, self.port125_byte());
    }

    fn poll_port127(&mut self, bus: &mut PortBus) -> bool {
        let m = bus.read_byte(127);
        self.set_flame((m & 1) == 1, false, bus)
    }

    fn step_thermal(&mut self, bus: &mut PortBus) -> bool {
        if self.is_flame {
            if self.temperature < Self::MAX_TEMP {
                return self.set_temperature(self.temperature + 1, bus);
            }
            return false;
        }
        if self.temperature > self.air_temperature {
            return self.set_temperature(self.temperature - 1, bus);
        }
        if self.temperature < self.air_temperature {
            return self.set_temperature(self.temperature + 1, bus);
        }
        false
    }

    pub fn tick(&mut self, dt_ms: u32, bus: &mut PortBus) -> bool {
        let mut changed = false;

        self.port127_acc_ms = self.port127_acc_ms.saturating_add(dt_ms);
        while self.port127_acc_ms >= Self::PORT127_POLL_MS {
            self.port127_acc_ms -= Self::PORT127_POLL_MS;
            if self.poll_port127(bus) {
                changed = true;
            }
        }

        let thermal_period = if self.is_flame {
            Self::HEAT_INTERVAL_MS
        } else {
            Self::COOL_INTERVAL_MS
        };

        self.temp_acc_ms = self.temp_acc_ms.saturating_add(dt_ms);
        while self.temp_acc_ms >= thermal_period {
            self.temp_acc_ms -= thermal_period;
            if self.step_thermal(bus) {
                changed = true;
            }
        }

        self.anim_acc_ms = self.anim_acc_ms.saturating_add(dt_ms);
        while self.anim_acc_ms >= Self::ANIM_INTERVAL_MS {
            self.anim_acc_ms -= Self::ANIM_INTERVAL_MS;
            if self.is_flame {
                self.flame_blink = !self.flame_blink;
                changed = true;
            }
        }

        changed
    }

    pub fn tick_once(&mut self, bus: &mut PortBus) -> bool {
        let flame_changed = self.poll_port127(bus);
        let temp_changed = self.step_thermal(bus);
        if self.is_flame {
            self.flame_blink = !self.flame_blink;
        }
        flame_changed || temp_changed
    }

    pub fn reset(&mut self) {
        self.port127_acc_ms = 0;
        self.temp_acc_ms = 0;
        self.anim_acc_ms = 0;
        self.temperature = 0;
        self.air_temperature = 0;
        self.is_flame = true;
        self.flame_blink = true;
    }
}

// ============================================================================
// 5. Robot (Ports 9, 10, 11 — 9x6 Grid Arena)
// ============================================================================

pub const ROBOT_GRID_WIDTH: usize = 9;
pub const ROBOT_GRID_HEIGHT: usize = 6;

pub mod robot_cell {
    pub const EMPTY: u8 = 0;
    pub const ROBOT_0: u8 = 1;
    pub const ROBOT_90: u8 = 2;
    pub const ROBOT_180: u8 = 3;
    pub const ROBOT_270: u8 = 4;
    pub const WALL: u8 = 7;
    pub const LAMP_ON: u8 = 10;
    pub const LAMP_OFF: u8 = 11;
}

pub const DEFAULT_ROBOT_MAP: [u8; 54] = [
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0b, 0x00, // y=0
    0x00, 0x0b, 0x00, 0x00, 0x07, 0x00, 0x00, 0x00, 0x07, // y=1
    0x0b, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, // y=2
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // y=3
    0x00, 0x00, 0x07, 0x00, 0x00, 0x00, 0x00, 0x0b, 0x00, // y=4
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // y=5
];

fn direction_to_cell_id(dir: u16) -> u8 {
    match dir % 360 {
        0 => robot_cell::ROBOT_0,
        90 => robot_cell::ROBOT_90,
        180 => robot_cell::ROBOT_180,
        270 => robot_cell::ROBOT_270,
        _ => robot_cell::ROBOT_90,
    }
}

fn cell_id_to_direction(cell: u8) -> Option<u16> {
    match cell {
        robot_cell::ROBOT_0 => Some(0),
        robot_cell::ROBOT_90 => Some(90),
        robot_cell::ROBOT_180 => Some(180),
        robot_cell::ROBOT_270 => Some(270),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum RobotAnim {
    #[default]
    None,
    Move,
    TurnLeft,
    TurnRight,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Point2i {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RobotModel {
    pub grid: Vec<u8>,
    pub robot_x: i32,
    pub robot_y: i32,
    pub direction: u16,
    pub visual_angle: u16,
    pub move_offset_px: Point2i,
    pub command_register: u8,
    pub data_register: u8,
    pub status_register: u8,
    #[serde(skip)]
    poll_acc_ms: u32,
    #[serde(skip)]
    anim_type: RobotAnim,
    #[serde(skip)]
    anim_elapsed_ms: u32,
    #[serde(skip)]
    move_delta: Point2i,
}

impl Default for RobotModel {
    fn default() -> Self {
        Self::new()
    }
}

impl RobotModel {
    pub const POLL_INTERVAL_MS: u32 = 117;
    pub const MOVE_DURATION_MS: u32 = 32;
    pub const TURN_DURATION_MS: u32 = 250;

    pub fn new() -> Self {
        let mut m = Self {
            grid: DEFAULT_ROBOT_MAP.to_vec(),
            robot_x: 3,
            robot_y: 2,
            direction: 90,
            visual_angle: 90,
            move_offset_px: Point2i { x: 0, y: 0 },
            command_register: 0,
            data_register: 0,
            status_register: 0,
            poll_acc_ms: 0,
            anim_type: RobotAnim::None,
            anim_elapsed_ms: 0,
            move_delta: Point2i { x: 0, y: 0 },
        };
        m.sync_robot_from_grid();
        m
    }

    pub fn has_data_ready(&self) -> bool {
        (self.status_register & 0x01) != 0
    }

    pub fn is_busy(&self) -> bool {
        (self.status_register & 0x02) != 0
    }

    pub fn has_error(&self) -> bool {
        (self.status_register & 0x04) != 0
    }

    pub fn get_cell(&self, x: i32, y: i32) -> u8 {
        if x < 0 || x >= ROBOT_GRID_WIDTH as i32 || y < 0 || y >= ROBOT_GRID_HEIGHT as i32 {
            return robot_cell::WALL;
        }
        self.grid[(y as usize) * ROBOT_GRID_WIDTH + (x as usize)]
    }

    pub fn set_cell(&mut self, x: i32, y: i32, cell: u8) {
        if x < 0 || x >= ROBOT_GRID_WIDTH as i32 || y < 0 || y >= ROBOT_GRID_HEIGHT as i32 {
            return;
        }
        let idx = (y as usize) * ROBOT_GRID_WIDTH + (x as usize);
        if let Some(dir) = cell_id_to_direction(cell) {
            for slot in &mut self.grid {
                if cell_id_to_direction(*slot).is_some() {
                    *slot = robot_cell::EMPTY;
                }
            }
            self.grid[idx] = cell;
            self.robot_x = x;
            self.robot_y = y;
            self.direction = dir;
            self.visual_angle = dir;
            return;
        }
        if cell_id_to_direction(self.grid[idx]).is_some() {
            return;
        }
        self.grid[idx] = cell;
    }

    pub fn cycle_cell(&mut self, x: i32, y: i32) {
        if x < 0 || x >= ROBOT_GRID_WIDTH as i32 || y < 0 || y >= ROBOT_GRID_HEIGHT as i32 {
            return;
        }
        let idx = (y as usize) * ROBOT_GRID_WIDTH + (x as usize);
        let cur = self.get_cell(x, y);
        if let Some(dir) = cell_id_to_direction(cur) {
            let next_dir = (dir + 90) % 360;
            self.direction = next_dir;
            self.visual_angle = next_dir;
            self.grid[idx] = direction_to_cell_id(next_dir);
            return;
        }
        let next = match cur {
            robot_cell::EMPTY => robot_cell::WALL,
            robot_cell::WALL => robot_cell::LAMP_OFF,
            robot_cell::LAMP_OFF => robot_cell::LAMP_ON,
            robot_cell::LAMP_ON => robot_cell::EMPTY,
            _ => robot_cell::WALL,
        };
        self.grid[idx] = next;
    }

    pub fn export_map_bytes(&self) -> Vec<u8> {
        self.grid.clone()
    }

    pub fn import_map_bytes(&mut self, bytes: &[u8]) {
        if bytes.len() < 54 {
            return;
        }
        self.grid.copy_from_slice(&bytes[..54]);
        self.sync_robot_from_grid();
    }

    fn sync_robot_from_grid(&mut self) {
        for y in 0..ROBOT_GRID_HEIGHT {
            for x in 0..ROBOT_GRID_WIDTH {
                let cell = self.grid[y * ROBOT_GRID_WIDTH + x];
                if let Some(dir) = cell_id_to_direction(cell) {
                    self.robot_x = x as i32;
                    self.robot_y = y as i32;
                    self.direction = dir;
                    self.visual_angle = dir;
                    return;
                }
            }
        }
    }

    pub fn on_activate(&mut self, bus: &mut PortBus) {
        self.command_register = bus.read_byte(9);
        self.data_register = bus.read_byte(10);
        bus.write_byte(11, self.status_register);
    }

    fn front_coords(&self) -> (i32, i32, i32, i32) {
        let (dx, dy) = match self.direction {
            0 => (1, 0),
            90 => (0, -1),
            180 => (-1, 0),
            270 => (0, 1),
            _ => (0, 0),
        };
        (self.robot_x + dx, self.robot_y + dy, dx, dy)
    }

    fn write_status(&self, bus: &mut PortBus) {
        bus.write_byte(11, self.status_register);
    }

    fn set_busy(&mut self, busy: bool) {
        if busy {
            self.status_register |= 0x02;
        } else {
            self.status_register &= !0x02;
        }
    }

    fn set_error(&mut self, err: bool) {
        if err {
            self.status_register |= 0x04;
        } else {
            self.status_register &= !0x04;
        }
    }

    fn execute_command(&mut self, cmd: u8, bus: &mut PortBus) {
        if cmd == 0 {
            return;
        }

        if self.is_busy() {
            self.set_error(true);
            self.write_status(bus);
            return;
        }

        self.set_error(false);

        match cmd {
            1 => {
                // Move forward 1 cell
                let (tx, ty, dx, dy) = self.front_coords();
                if tx < 0
                    || tx >= ROBOT_GRID_WIDTH as i32
                    || ty < 0
                    || ty >= ROBOT_GRID_HEIGHT as i32
                    || self.get_cell(tx, ty) != robot_cell::EMPTY
                {
                    self.set_error(true);
                    self.write_status(bus);
                    return;
                }

                let old_idx = (self.robot_y as usize) * ROBOT_GRID_WIDTH + (self.robot_x as usize);
                let new_idx = (ty as usize) * ROBOT_GRID_WIDTH + (tx as usize);
                self.grid[old_idx] = robot_cell::EMPTY;
                self.grid[new_idx] = direction_to_cell_id(self.direction);
                self.robot_x = tx;
                self.robot_y = ty;

                self.anim_type = RobotAnim::Move;
                self.anim_elapsed_ms = 0;
                self.move_delta = Point2i { x: dx, y: dy };
                self.move_offset_px = Point2i { x: -dx * 32, y: -dy * 32 };
                self.set_busy(true);
                self.write_status(bus);
            }
            2 => {
                // Turn left (+90 deg CCW)
                self.direction = (self.direction + 90) % 360;
                let idx = (self.robot_y as usize) * ROBOT_GRID_WIDTH + (self.robot_x as usize);
                self.grid[idx] = direction_to_cell_id(self.direction);
                self.visual_angle = (self.direction + 360 - 45) % 360;
                self.anim_type = RobotAnim::TurnLeft;
                self.anim_elapsed_ms = 0;
                self.set_busy(true);
                self.write_status(bus);
            }
            3 => {
                // Turn right (-90 deg CW)
                self.direction = (self.direction + 270) % 360;
                let idx = (self.robot_y as usize) * ROBOT_GRID_WIDTH + (self.robot_x as usize);
                self.grid[idx] = direction_to_cell_id(self.direction);
                self.visual_angle = (self.direction + 45) % 360;
                self.anim_type = RobotAnim::TurnRight;
                self.anim_elapsed_ms = 0;
                self.set_busy(true);
                self.write_status(bus);
            }
            4 => {
                // Examine cell in front
                let (tx, ty, _, _) = self.front_coords();
                let mut result = 255u8;
                if tx >= 0
                    && tx < ROBOT_GRID_WIDTH as i32
                    && ty >= 0
                    && ty < ROBOT_GRID_HEIGHT as i32
                {
                    let cell = self.get_cell(tx, ty);
                    result = match cell {
                        robot_cell::EMPTY => 0,
                        robot_cell::LAMP_ON => 7,
                        robot_cell::LAMP_OFF => 8,
                        _ => 255,
                    };
                }
                self.data_register = result;
                bus.write_byte(10, result);
                // Bit 0 stays 1 forever after first examine (exact VB6 quirk)
                self.status_register |= 0x01;
                self.set_busy(false);
                self.write_status(bus);
            }
            5 => {
                // Switch ON lamp in front
                let (tx, ty, _, _) = self.front_coords();
                if tx >= 0
                    && tx < ROBOT_GRID_WIDTH as i32
                    && ty >= 0
                    && ty < ROBOT_GRID_HEIGHT as i32
                    && self.get_cell(tx, ty) == robot_cell::LAMP_OFF
                {
                    let idx = (ty as usize) * ROBOT_GRID_WIDTH + (tx as usize);
                    self.grid[idx] = robot_cell::LAMP_ON;
                    self.write_status(bus);
                } else {
                    self.set_error(true);
                    self.write_status(bus);
                }
            }
            6 => {
                // Switch OFF lamp in front
                let (tx, ty, _, _) = self.front_coords();
                if tx >= 0
                    && tx < ROBOT_GRID_WIDTH as i32
                    && ty >= 0
                    && ty < ROBOT_GRID_HEIGHT as i32
                    && self.get_cell(tx, ty) == robot_cell::LAMP_ON
                {
                    let idx = (ty as usize) * ROBOT_GRID_WIDTH + (tx as usize);
                    self.grid[idx] = robot_cell::LAMP_OFF;
                    self.write_status(bus);
                } else {
                    self.set_error(true);
                    self.write_status(bus);
                }
            }
            _ => {
                self.set_error(true);
                self.write_status(bus);
            }
        }
    }

    fn advance_animation(&mut self, dt_ms: u32, bus: &mut PortBus) -> bool {
        if self.anim_type == RobotAnim::None {
            return false;
        }
        self.anim_elapsed_ms = self.anim_elapsed_ms.saturating_add(dt_ms);
        if self.anim_type == RobotAnim::Move {
            if self.anim_elapsed_ms >= Self::MOVE_DURATION_MS {
                self.anim_type = RobotAnim::None;
                self.move_offset_px = Point2i { x: 0, y: 0 };
                self.set_busy(false);
                self.write_status(bus);
            } else {
                let remaining = (Self::MOVE_DURATION_MS - self.anim_elapsed_ms) as i32;
                self.move_offset_px = Point2i {
                    x: -self.move_delta.x * remaining,
                    y: -self.move_delta.y * remaining,
                };
            }
            return true;
        }

        if self.anim_elapsed_ms >= Self::TURN_DURATION_MS {
            self.anim_type = RobotAnim::None;
            self.visual_angle = self.direction;
            self.set_busy(false);
            self.write_status(bus);
            return true;
        }

        false
    }

    pub fn tick(&mut self, dt_ms: u32, bus: &mut PortBus) -> bool {
        let mut changed = self.advance_animation(dt_ms, bus);

        self.poll_acc_ms = self.poll_acc_ms.saturating_add(dt_ms);
        while self.poll_acc_ms >= Self::POLL_INTERVAL_MS {
            self.poll_acc_ms -= Self::POLL_INTERVAL_MS;
            let byte_t = bus.read_byte(9);
            if byte_t != self.command_register {
                self.command_register = byte_t;
                self.execute_command(byte_t, bus);
                changed = true;
            }
        }

        changed
    }

    pub fn tick_once(&mut self, bus: &mut PortBus, complete_animations: bool) -> bool {
        let mut changed = false;
        if complete_animations && self.anim_type != RobotAnim::None {
            self.advance_animation(1000, bus);
            changed = true;
        }

        let byte_t = bus.read_byte(9);
        if byte_t != self.command_register {
            self.command_register = byte_t;
            self.execute_command(byte_t, bus);
            changed = true;
        }

        if complete_animations && self.anim_type != RobotAnim::None {
            self.advance_animation(1000, bus);
            changed = true;
        }
        changed
    }

    pub fn reset_map(&mut self, bus: &mut PortBus) {
        self.reset();
        bus.write_byte(9, 0);
        bus.write_byte(10, 0);
        bus.write_byte(11, 0);
    }

    pub fn reset(&mut self) {
        self.poll_acc_ms = 0;
        self.grid = DEFAULT_ROBOT_MAP.to_vec();
        self.sync_robot_from_grid();
        self.anim_type = RobotAnim::None;
        self.anim_elapsed_ms = 0;
        self.move_offset_px = Point2i { x: 0, y: 0 };
        self.command_register = 0;
        self.data_register = 0;
        self.status_register = 0;
    }
}

// ============================================================================
// 6. Printer (Port 130, Handshaked Byte)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrinterModel {
    pub lines: Vec<String>,
    pub cursor_row: usize,
    pub cursor_col: usize,
    pub page_count: u32,
    pub beep_count: u64,
    pub last_beep_timestamp: u64,
    pub total_chars: u64,
    #[serde(skip)]
    acc_ms: u32,
}

impl Default for PrinterModel {
    fn default() -> Self {
        Self::new()
    }
}

impl PrinterModel {
    pub const POLL_INTERVAL_MS: u32 = 200;
    pub const MAX_COLS: usize = 80;

    pub fn new() -> Self {
        Self {
            lines: vec![String::new()],
            cursor_row: 0,
            cursor_col: 0,
            page_count: 1,
            beep_count: 0,
            last_beep_timestamp: 0,
            total_chars: 0,
            acc_ms: 0,
        }
    }

    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    pub fn on_activate(&mut self, bus: &mut PortBus) {
        self.tick_once(bus);
    }

    pub fn clear(&mut self) {
        self.lines = vec![String::new()];
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.page_count += 1;
    }

    pub fn print_byte(&mut self, byte_char: u8) {
        if byte_char == 0 {
            return;
        }
        match byte_char {
            7 => {
                // BEL
                self.beep_count += 1;
                self.last_beep_timestamp = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0);
                return;
            }
            9 => {
                // TAB: VB6 frmPrinter outputs 4 newlines
                for _ in 0..4 {
                    self.newline();
                }
                return;
            }
            12 => {
                // FF: new page
                self.clear();
                return;
            }
            13 => {
                // CR: CurrentX = 0 without line feed
                self.cursor_col = 0;
                return;
            }
            10 => {
                // LF: advance line
                self.newline();
                return;
            }
            _ => {}
        }

        if self.cursor_col >= Self::MAX_COLS {
            self.newline();
        }

        while self.lines.len() <= self.cursor_row {
            self.lines.push(String::new());
        }

        let ch = byte_char as char;
        let mut chars: Vec<char> = self.lines[self.cursor_row].chars().collect();
        if self.cursor_col >= chars.len() {
            chars.resize(self.cursor_col, ' ');
            chars.push(ch);
        } else {
            chars[self.cursor_col] = ch;
        }
        self.lines[self.cursor_row] = chars.into_iter().collect();
        self.cursor_col += 1;
        self.total_chars += 1;
    }

    fn newline(&mut self) {
        self.cursor_row += 1;
        self.cursor_col = 0;
        while self.lines.len() <= self.cursor_row {
            self.lines.push(String::new());
        }
    }

    pub fn tick(&mut self, dt_ms: u32, bus: &mut PortBus) -> bool {
        self.acc_ms = self.acc_ms.saturating_add(dt_ms);
        let mut changed = false;
        while self.acc_ms >= Self::POLL_INTERVAL_MS {
            self.acc_ms -= Self::POLL_INTERVAL_MS;
            if self.tick_once(bus) {
                changed = true;
            }
        }
        changed
    }

    pub fn tick_once(&mut self, bus: &mut PortBus) -> bool {
        let byte_char = bus.read_byte(130);
        if byte_char == 0 {
            return false;
        }
        self.print_byte(byte_char);
        bus.write_byte(130, 0);
        true
    }

    pub fn reset(&mut self) {
        self.acc_ms = 0;
        self.lines = vec![String::new()];
        self.cursor_row = 0;
        self.cursor_col = 0;
        self.page_count = 1;
        self.beep_count = 0;
        self.last_beep_timestamp = 0;
        self.total_chars = 0;
    }
}

// ============================================================================
// 7. Simple I/O (Port 110 Byte, Ports 112..113 Word)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SimpleIoModel {
    pub byte110: u8,
    pub word112: u16,
    pub signed_word112: i16,
    #[serde(skip)]
    acc_ms: u32,
}

impl Default for SimpleIoModel {
    fn default() -> Self {
        Self::new()
    }
}

impl SimpleIoModel {
    pub const POLL_INTERVAL_MS: u32 = 100;

    pub fn new() -> Self {
        Self {
            byte110: 0,
            word112: 0,
            signed_word112: 0,
            acc_ms: 0,
        }
    }

    pub fn on_activate(&mut self, bus: &PortBus) {
        self.tick_once(bus);
    }

    pub fn write_byte110(&mut self, value: u8, bus: &mut PortBus) {
        bus.write_byte(110, value);
        self.tick_once(bus);
    }

    pub fn write_word112(&mut self, value: u16, bus: &mut PortBus) {
        bus.write_word(112, value);
        self.tick_once(bus);
    }

    pub fn tick(&mut self, dt_ms: u32, bus: &PortBus) -> bool {
        self.acc_ms = self.acc_ms.saturating_add(dt_ms);
        let mut changed = false;
        while self.acc_ms >= Self::POLL_INTERVAL_MS {
            self.acc_ms -= Self::POLL_INTERVAL_MS;
            if self.tick_once(bus) {
                changed = true;
            }
        }
        changed
    }

    pub fn tick_once(&mut self, bus: &PortBus) -> bool {
        let b = bus.read_byte(110);
        let w = bus.read_word(112);
        let sw = to_signed16(w);
        let changed = b != self.byte110 || w != self.word112;
        self.byte110 = b;
        self.word112 = w;
        self.signed_word112 = sw;
        changed
    }

    pub fn reset(&mut self) {
        self.acc_ms = 0;
        self.byte110 = 0;
        self.word112 = 0;
        self.signed_word112 = 0;
    }
}

// ============================================================================
// 8. VGA State (Port 986 / 03DAh Toggle 00h <-> FFh)
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VgaStateModel {
    pub value: u8,
    pub toggle_count: u64,
    #[serde(skip)]
    acc_ms: u32,
}

impl Default for VgaStateModel {
    fn default() -> Self {
        Self::new()
    }
}

impl VgaStateModel {
    pub const PORT: u16 = 986; // 0x03DA
    pub const POLL_INTERVAL_MS: u32 = 1000;

    pub fn new() -> Self {
        Self {
            value: 0,
            toggle_count: 0,
            acc_ms: 0,
        }
    }

    pub fn on_activate(&mut self, bus: &PortBus) {
        self.value = if bus.read_byte(Self::PORT) == 0xFF { 255 } else { 0 };
    }

    pub fn toggle(&mut self, bus: &mut PortBus) -> bool {
        self.value = if self.value == 0 { 255 } else { 0 };
        self.toggle_count += 1;
        bus.write_byte(Self::PORT, self.value);
        true
    }

    pub fn tick(&mut self, dt_ms: u32, bus: &mut PortBus) -> bool {
        self.acc_ms = self.acc_ms.saturating_add(dt_ms);
        let mut changed = false;
        while self.acc_ms >= Self::POLL_INTERVAL_MS {
            self.acc_ms -= Self::POLL_INTERVAL_MS;
            if self.toggle(bus) {
                changed = true;
            }
        }
        changed
    }

    pub fn tick_once(&mut self, bus: &mut PortBus) -> bool {
        self.toggle(bus)
    }

    pub fn reset(&mut self) {
        self.acc_ms = 0;
        self.value = 0;
        self.toggle_count = 0;
    }
}

// ============================================================================
// DeviceManager
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceManager {
    pub led_display: LedDisplayModel,
    pub traffic_lights: TrafficLightsModel,
    pub stepper_motor: StepperMotorModel,
    pub thermometer: ThermometerModel,
    pub robot: RobotModel,
    pub printer: PrinterModel,
    pub simple: SimpleIoModel,
    pub vga_state: VgaStateModel,
    pub active: Vec<VirtualDeviceId>,
    pub version: u64,
}

impl Default for DeviceManager {
    fn default() -> Self {
        Self::new()
    }
}

impl DeviceManager {
    pub fn new() -> Self {
        Self {
            led_display: LedDisplayModel::new(),
            traffic_lights: TrafficLightsModel::new(),
            stepper_motor: StepperMotorModel::new(),
            thermometer: ThermometerModel::new(),
            robot: RobotModel::new(),
            printer: PrinterModel::new(),
            simple: SimpleIoModel::new(),
            vga_state: VgaStateModel::new(),
            active: Vec::new(),
            version: 0,
        }
    }

    pub fn get_active_devices(&self) -> &[VirtualDeviceId] {
        &self.active
    }

    pub fn is_active(&self, id: VirtualDeviceId) -> bool {
        self.active.contains(&id)
    }

    fn activate_model(&mut self, id: VirtualDeviceId, bus: &mut PortBus) {
        match id {
            VirtualDeviceId::LedDisplay => self.led_display.on_activate(bus),
            VirtualDeviceId::TrafficLights => self.traffic_lights.on_activate(bus),
            VirtualDeviceId::StepperMotor => self.stepper_motor.on_activate(bus),
            VirtualDeviceId::Thermometer => self.thermometer.on_activate(bus),
            VirtualDeviceId::Robot => self.robot.on_activate(bus),
            VirtualDeviceId::Printer => self.printer.on_activate(bus),
            VirtualDeviceId::Simple => self.simple.on_activate(bus),
            VirtualDeviceId::VgaState => self.vga_state.on_activate(bus),
        }
    }

    pub fn activate(&mut self, id: VirtualDeviceId, bus: &mut PortBus) {
        if !self.active.contains(&id) {
            self.active.push(id);
            self.activate_model(id, bus);
            self.version += 1;
        }
    }

    pub fn deactivate(&mut self, id: VirtualDeviceId) {
        if let Some(pos) = self.active.iter().position(|d| *d == id) {
            self.active.remove(pos);
            self.version += 1;
        }
    }

    pub fn set_active_devices(&mut self, ids: &[VirtualDeviceId], bus: &mut PortBus) {
        let mut changed = false;
        let before_len = self.active.len();
        self.active.retain(|d| ids.contains(d));
        if self.active.len() != before_len {
            changed = true;
        }
        for &id in ids {
            if !self.active.contains(&id) {
                self.active.push(id);
                self.activate_model(id, bus);
                changed = true;
            }
        }
        if changed {
            self.version += 1;
        }
    }

    pub fn activate_from_source(&mut self, source: &str, bus: &mut PortBus) -> Vec<VirtualDeviceId> {
        let ids = parse_start_directives(source);
        for &id in &ids {
            self.activate(id, bus);
        }
        ids
    }

    fn tick_one_device(&mut self, id: VirtualDeviceId, dt_ms: u32, bus: &mut PortBus) -> bool {
        match id {
            VirtualDeviceId::LedDisplay => self.led_display.tick(dt_ms, bus),
            VirtualDeviceId::TrafficLights => self.traffic_lights.tick(dt_ms, bus),
            VirtualDeviceId::StepperMotor => self.stepper_motor.tick(dt_ms, bus),
            VirtualDeviceId::Thermometer => self.thermometer.tick(dt_ms, bus),
            VirtualDeviceId::Robot => self.robot.tick(dt_ms, bus),
            VirtualDeviceId::Printer => self.printer.tick(dt_ms, bus),
            VirtualDeviceId::Simple => self.simple.tick(dt_ms, bus),
            VirtualDeviceId::VgaState => self.vga_state.tick(dt_ms, bus),
        }
    }

    fn tick_once_device(&mut self, id: VirtualDeviceId, bus: &mut PortBus) -> bool {
        match id {
            VirtualDeviceId::LedDisplay => self.led_display.tick_once(bus),
            VirtualDeviceId::TrafficLights => self.traffic_lights.tick_once(bus),
            VirtualDeviceId::StepperMotor => self.stepper_motor.tick_once(bus),
            VirtualDeviceId::Thermometer => self.thermometer.tick_once(bus),
            VirtualDeviceId::Robot => self.robot.tick_once(bus, true),
            VirtualDeviceId::Printer => self.printer.tick_once(bus),
            VirtualDeviceId::Simple => self.simple.tick_once(bus),
            VirtualDeviceId::VgaState => self.vga_state.tick_once(bus),
        }
    }

    pub fn tick(&mut self, dt_ms: u32, bus: &mut PortBus) -> bool {
        let active_copy = self.active.clone();
        let mut any_changed = false;
        for id in active_copy {
            if self.tick_one_device(id, dt_ms, bus) {
                any_changed = true;
            }
        }
        if any_changed {
            self.version += 1;
        }
        any_changed
    }

    pub fn tick_all_once(&mut self, bus: &mut PortBus) -> bool {
        self.tick_all_once_ext(false, bus)
    }

    pub fn tick_all_once_ext(&mut self, include_inactive: bool, bus: &mut PortBus) -> bool {
        let targets: Vec<VirtualDeviceId> = if include_inactive {
            ALL_DEVICE_IDS.to_vec()
        } else {
            self.active.clone()
        };
        let mut any_changed = false;
        for id in targets {
            if self.tick_once_device(id, bus) {
                any_changed = true;
            }
        }
        if any_changed {
            self.version += 1;
        }
        any_changed
    }

    pub fn reset(&mut self, bus: &mut PortBus, reset_bus: bool) {
        if reset_bus {
            bus.reset();
        }
        self.led_display.reset();
        self.traffic_lights.reset();
        self.stepper_motor.reset();
        self.thermometer.reset();
        self.robot.reset();
        self.printer.reset();
        self.simple.reset();
        self.vga_state.reset();

        let active_copy = self.active.clone();
        for id in active_copy {
            self.activate_model(id, bus);
        }
        self.version += 1;
    }

    pub fn sync_io_files(
        &self,
        bus: &mut PortBus,
        io_path: Option<&std::path::Path>,
        hw_path: Option<&std::path::Path>,
    ) -> std::io::Result<()> {
        bus.sync_io_files(io_path, hw_path)
    }
}
